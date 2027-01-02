use std::fs;
use std::path::Path;
use std::sync::Arc;

use tract_onnx::prelude::*;
use tract_onnx::tract_core::ndarray::{Array2, Array4};

use super::tokenizer::BertTokenizer;
use super::{LocalPackManifest, LocalProjection};
use crate::embedding::template::l2_normalize;
use crate::error::AppError;
use crate::model_pack;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextInputKind {
    Ids,
    Mask,
    Types,
}

struct Projection {
    in_dim: usize,
    out_dim: usize,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

struct LoadedText {
    model: Arc<TypedRunnableModel>,
    inputs: Vec<TextInputKind>,
    output_index: usize,
    dtype: String,
    max_tokens: usize,
}

pub struct LocalEngine {
    pack: LocalPackManifest,
    tokenizer: BertTokenizer,
    vision: Arc<TypedRunnableModel>,
    vision_output: usize,
    vision_projection: Option<Projection>,
    text: LoadedText,
    text_projection: Option<Projection>,
}

fn clear_intermediate_facts(model: &mut InferenceModel) -> TractResult<()> {
    let inputs: Vec<OutletId> = model.input_outlets()?.to_vec();
    for node_id in 0..model.nodes().len() {
        if model.nodes()[node_id].op.name() == "Const" {
            continue;
        }
        for slot in 0..model.nodes()[node_id].outputs.len() {
            let outlet = OutletId::new(node_id, slot);
            if inputs.contains(&outlet) {
                continue;
            }
            model.set_outlet_fact(outlet, InferenceFact::default())?;
        }
    }
    Ok(())
}

fn load_onnx(path: &Path) -> TractResult<InferenceModel> {
    let mut model = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_path(path)?;
    clear_intermediate_facts(&mut model)?;
    Ok(model)
}

fn input_name(model: &InferenceModel, outlet: OutletId) -> &str {
    model
        .outlet_label(outlet)
        .unwrap_or(&model.nodes()[outlet.node].name)
}

fn output_index(model: &InferenceModel, name: &str) -> TractResult<usize> {
    let outputs = model.output_outlets()?.to_vec();
    outputs
        .iter()
        .position(|outlet| model.outlet_label(*outlet) == Some(name))
        .ok_or_else(|| anyhow::anyhow!("model output not found: {name}"))
}

fn short_error(err: impl std::fmt::Display) -> AppError {
    let text: String = err.to_string().chars().take(240).collect();
    AppError::with_detail("embeddingLocalInferenceFailed", text)
}

fn load_projection(
    dir: &Path,
    spec: &Option<LocalProjection>,
) -> Result<Option<Projection>, AppError> {
    let Some(spec) = spec else {
        return Ok(None);
    };
    let in_dim = spec.in_dim as usize;
    let out_dim = spec.out_dim as usize;
    let raw = fs::read(dir.join(&spec.file)).map_err(short_error)?;
    let expected = in_dim
        .checked_mul(out_dim)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| AppError::new("embeddingLocalInferenceFailed"))?;
    if raw.len() != expected {
        return Err(AppError::new("embeddingLocalInferenceFailed"));
    }
    let weights: Vec<f32> = raw
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    if weights.iter().any(|v| !v.is_finite()) {
        return Err(AppError::new("embeddingLocalInferenceFailed"));
    }
    let bias = if let Some(file) = &spec.bias_file {
        let raw = fs::read(dir.join(file)).map_err(short_error)?;
        if raw.len() != out_dim * 4 {
            return Err(AppError::new("embeddingLocalInferenceFailed"));
        }
        let values: Vec<f32> = raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        if values.iter().any(|v| !v.is_finite()) {
            return Err(AppError::new("embeddingLocalInferenceFailed"));
        }
        values
    } else {
        vec![0.0; out_dim]
    };
    Ok(Some(Projection {
        in_dim,
        out_dim,
        weights,
        bias,
    }))
}

fn datum_type(name: &str) -> TractResult<DatumType> {
    match name {
        "int32" => Ok(i32::datum_type()),
        _ => Ok(i64::datum_type()),
    }
}

impl LocalEngine {
    pub fn load(pack: &LocalPackManifest, dir: &Path) -> Result<Self, AppError> {
        if !dir.is_dir() {
            return Err(AppError::new("embeddingModelNotInstalled"));
        }
        pack.validate()
            .map_err(|reason| AppError::with_detail("embeddingLocalInferenceFailed", reason))?;
        model_pack::verify_dir(dir, &pack.pack_files()).map_err(short_error)?;
        let tokenizer = BertTokenizer::load(dir, &pack.tokenizer).map_err(short_error)?;
        let crop = pack.preprocess.crop_size as i64;

        // Vision encoder.
        let mut vision_model = load_onnx(&dir.join(&pack.vision.file)).map_err(short_error)?;
        let vision_inputs = vision_model.input_outlets().map_err(short_error)?.to_vec();
        if vision_inputs.len() != 1
            || input_name(&vision_model, vision_inputs[0]) != pack.vision.input
        {
            return Err(AppError::with_detail(
                "embeddingLocalInferenceFailed",
                "visionInputMismatch",
            ));
        }
        let vision_output =
            output_index(&vision_model, &pack.vision.output).map_err(short_error)?;
        vision_model
            .set_input_fact(
                0,
                InferenceFact::dt_shape(
                    f32::datum_type(),
                    tvec![
                        TDim::from(1),
                        TDim::from(3),
                        TDim::from(crop),
                        TDim::from(crop)
                    ],
                ),
            )
            .map_err(short_error)?;
        let vision = vision_model
            .into_typed()
            .and_then(|m| m.into_decluttered())
            .and_then(|m| m.into_optimized())
            .and_then(|m| m.into_runnable())
            .map_err(short_error)?;
        let vision_projection = load_projection(dir, &pack.vision.projection)?;

        // Text encoder.
        let mut text_model = load_onnx(&dir.join(&pack.text.file)).map_err(short_error)?;
        let text_inputs = text_model.input_outlets().map_err(short_error)?.to_vec();
        let mut kinds = Vec::with_capacity(text_inputs.len());
        let mut seen_ids = false;
        let mut seen_mask = false;
        let mut seen_types = false;
        let dtype = datum_type(&pack.tokenizer.dtype).map_err(short_error)?;
        for (index, outlet) in text_inputs.iter().enumerate() {
            let label = input_name(&text_model, *outlet);
            let kind = if label == pack.text.input_ids {
                seen_ids = true;
                TextInputKind::Ids
            } else if label == pack.text.attention_mask {
                seen_mask = true;
                TextInputKind::Mask
            } else if pack.text.token_type_ids.as_deref() == Some(label) {
                seen_types = true;
                TextInputKind::Types
            } else {
                return Err(AppError::with_detail(
                    "embeddingLocalInferenceFailed",
                    "textInputMismatch",
                ));
            };
            text_model
                .set_input_fact(
                    index,
                    InferenceFact::dt_shape(
                        dtype,
                        tvec![TDim::from(1), TDim::from(pack.tokenizer.max_tokens as i64)],
                    ),
                )
                .map_err(short_error)?;
            kinds.push(kind);
        }
        if !seen_ids
            || !seen_mask
            || (pack.text.token_type_ids.is_some() && !seen_types)
            || kinds.len() > 3
        {
            return Err(AppError::with_detail(
                "embeddingLocalInferenceFailed",
                "textInputMismatch",
            ));
        }
        let text_output = output_index(&text_model, &pack.text.output).map_err(short_error)?;
        let text_runnable = text_model
            .into_typed()
            .and_then(|m| m.into_decluttered())
            .and_then(|m| m.into_optimized())
            .and_then(|m| m.into_runnable())
            .map_err(short_error)?;
        let text_projection = load_projection(dir, &pack.text.projection)?;

        Ok(Self {
            tokenizer,
            vision,
            vision_output,
            vision_projection,
            text: LoadedText {
                model: text_runnable,
                inputs: kinds,
                output_index: text_output,
                dtype: pack.tokenizer.dtype.clone(),
                max_tokens: pack.tokenizer.max_tokens,
            },
            text_projection,
            pack: pack.clone(),
        })
    }

    fn finalize(
        output: &Tensor,
        pooling: &str,
        dim: u32,
        projection: &Option<Projection>,
        attention_mask: Option<&[i64]>,
    ) -> Result<Vec<f32>, AppError> {
        let view = output.to_plain_array_view::<f32>().map_err(short_error)?;
        let shape = view.shape().to_vec();
        let dim_usize = dim as usize;
        let pooled = if view.len() == dim_usize
            && (pooling == "none" || shape.len() == 1 || (shape.len() == 2 && shape[0] == 1))
        {
            let mut out = Vec::with_capacity(dim_usize);
            for &value in view.iter() {
                if !value.is_finite() {
                    return Err(AppError::new("embeddingLocalInferenceFailed"));
                }
                out.push(value);
            }
            out
        } else {
            let (seq, hidden) = match shape.as_slice() {
                [1, seq, hidden] => (*seq, *hidden),
                [seq, hidden] => (*seq, *hidden),
                _ => {
                    return Err(AppError::with_detail(
                        "embeddingLocalInferenceFailed",
                        "unexpectedOutputShape",
                    ))
                }
            };
            if seq == 0 || hidden == 0 {
                return Err(AppError::with_detail(
                    "embeddingLocalInferenceFailed",
                    "unexpectedOutputShape",
                ));
            }
            match pooling {
                "mean" => {
                    // Mask-weighted mean: padding tokens must not dilute the embedding.
                    let mask = attention_mask.filter(|mask| mask.len() == seq);
                    let weight_sum = match mask {
                        Some(mask) => mask.iter().filter(|value| **value != 0).count(),
                        None => seq,
                    };
                    if weight_sum == 0 {
                        return Err(AppError::with_detail(
                            "embeddingLocalInferenceFailed",
                            "emptyAttentionMask",
                        ));
                    }
                    let mut out = vec![0f32; hidden];
                    for (index, &value) in view.iter().enumerate() {
                        if !value.is_finite() {
                            return Err(AppError::new("embeddingLocalInferenceFailed"));
                        }
                        let token = index / hidden;
                        if matches!(mask, Some(mask) if mask[token] == 0) {
                            continue;
                        }
                        out[index % hidden] += value;
                    }
                    let inv = 1.0 / weight_sum as f32;
                    for value in &mut out {
                        *value *= inv;
                    }
                    out
                }
                "cls" => {
                    let mut out = Vec::with_capacity(hidden);
                    for (index, &value) in view.iter().enumerate() {
                        if !value.is_finite() {
                            return Err(AppError::new("embeddingLocalInferenceFailed"));
                        }
                        if index < hidden {
                            out.push(value);
                        }
                    }
                    out
                }
                _ => {
                    return Err(AppError::with_detail(
                        "embeddingLocalInferenceFailed",
                        "unexpectedOutputShape",
                    ))
                }
            }
        };
        let mut vector = if let Some(projection) = projection {
            if pooled.len() != projection.in_dim {
                return Err(AppError::with_detail(
                    "embeddingDimMismatch",
                    format!("expected {}, got {}", projection.in_dim, pooled.len()),
                ));
            }
            let mut out = projection.bias.clone();
            let out_dim = projection.out_dim;
            for (i, x) in pooled.iter().enumerate() {
                if *x != 0.0 {
                    let row = &projection.weights[i * out_dim..(i + 1) * out_dim];
                    for (o, w) in out.iter_mut().zip(row) {
                        *o += *x * *w;
                    }
                }
            }
            out
        } else {
            pooled
        };
        if vector.len() != dim_usize {
            return Err(AppError::with_detail(
                "embeddingDimMismatch",
                format!("expected {dim}, got {}", vector.len()),
            ));
        }
        l2_normalize(&mut vector)?;
        Ok(vector)
    }

    pub fn embed_image_tensor(&self, data: &[f32]) -> Result<Vec<f32>, AppError> {
        let crop = self.pack.preprocess.crop_size as usize;
        if data.len() != 3 * crop * crop {
            return Err(AppError::new("embeddingLocalInferenceFailed"));
        }
        let array =
            Array4::from_shape_vec((1, 3, crop, crop), data.to_vec()).map_err(short_error)?;
        let tensor: Tensor = array.into();
        let outputs = self.vision.run(tvec!(tensor.into())).map_err(short_error)?;
        let output = outputs
            .get(self.vision_output)
            .ok_or_else(|| AppError::new("embeddingLocalInferenceFailed"))?;
        Self::finalize(
            output,
            &self.pack.vision.pooling,
            self.pack.dim,
            &self.vision_projection,
            None,
        )
    }

    fn text_tensor(&self, values: &[i64]) -> Result<TValue, AppError> {
        if self.text.dtype == "int32" {
            let values: Vec<i32> = values.iter().map(|&v| v as i32).collect();
            let array =
                Array2::from_shape_vec((1, self.text.max_tokens), values).map_err(short_error)?;
            let tensor: Tensor = array.into();
            Ok(tensor.into())
        } else {
            let array = Array2::from_shape_vec((1, self.text.max_tokens), values.to_vec())
                .map_err(short_error)?;
            let tensor: Tensor = array.into();
            Ok(tensor.into())
        }
    }

    pub fn embed_text(&self, text: &str) -> Result<Vec<f32>, AppError> {
        let tokenized = self.tokenizer.tokenize(text);
        let mut inputs = Vec::with_capacity(self.text.inputs.len());
        for kind in &self.text.inputs {
            let values = match kind {
                TextInputKind::Ids => &tokenized.input_ids,
                TextInputKind::Mask => &tokenized.attention_mask,
                TextInputKind::Types => &tokenized.token_type_ids,
            };
            inputs.push(self.text_tensor(values)?);
        }
        let outputs = match inputs.len() {
            1 => self.text.model.run(tvec!(inputs.remove(0))),
            2 => self
                .text
                .model
                .run(tvec!(inputs.remove(0), inputs.remove(0))),
            3 => self
                .text
                .model
                .run(tvec!(inputs.remove(0), inputs.remove(0), inputs.remove(0))),
            _ => return Err(AppError::new("embeddingLocalInferenceFailed")),
        }
        .map_err(short_error)?;
        let output = outputs
            .get(self.text.output_index)
            .ok_or_else(|| AppError::new("embeddingLocalInferenceFailed"))?;
        Self::finalize(
            output,
            &self.pack.text.pooling,
            self.pack.dim,
            &self.text_projection,
            Some(&tokenized.attention_mask),
        )
    }
}
