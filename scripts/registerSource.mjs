import { registerHooks } from 'node:module'
import { extname } from 'node:path'

// 与 Vite 一致，允许 src 内的相对导入省略 .ts，测试使用真实的 Vue store。
const source = new URL('../src/', import.meta.url).href
registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.startsWith(source) && specifier.startsWith('.') && !extname(specifier)) {
      return next(specifier.endsWith('/i18n') ? specifier + '/index.ts' : specifier + '.ts', context)
    }
    return next(specifier, context)
  },
})
