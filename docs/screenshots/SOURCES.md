# 截图与演示图片来源

`docs/screenshots/` 中的截图均取自实际构建并运行的 Imagin 桌面端（Windows / Tauri 2 / WebView2，窗口 1360 × 880 CSS 像素、1.5× 缩放，原始捕获 2040 × 1320，转换为 WebP）。截图中的「灵感图库」是一个本地演示图库，共 30 张图片，分为 `01 深空`（6 张）、`02 自然`（11 张）、`03 城市`（6 张）、`04 艺术`（7 张），并演示了收藏与标签。

| 截图 | 内容 |
| --- | --- |
| [`gallery.webp`](gallery.webp) | 瀑布流主界面：文件夹目录树、收藏与标签、30 张演示图片 |
| [`lightbox.webp`](lightbox.webp) | 灯箱预览与图片信息面板（《星月夜》，已收藏，标签「夜空、绘画」） |
| [`grid.webp`](grid.webp) | 正方形网格视图 |
| [`settings.webp`](settings.webp) | 设置 → 缓存：缩略图参数与维护工具 |

## 演示图片许可与来源

演示图片全部取自 Wikimedia Commons。下载时通过 Commons API 逐张校验元数据，许可均为 **Public domain** 或 **CC0 1.0**（`AttributionRequired = false`，无署名要求）。为控制体积，在线原图按约 1400–2600 px 宽下载了较大尺寸的缩略版本；截图内的卡片、标签与信息面板由 Imagin 实际扫描并生成缩略图缓存后显示。以下仍列出作者与来源，便于追溯。

| 本地文件（`灵感图库/` 下） | 作者 / 来源 | 许可 | Wikimedia Commons 文件页 |
| --- | --- | --- | --- |
| `01 深空/蓝色弹珠.jpg` | NASA/Apollo 17 crew; taken by either Harrison Schmitt or Ron Evans | Public domain | [The Earth seen from Apollo 17.jpg](https://commons.wikimedia.org/wiki/File:The_Earth_seen_from_Apollo_17.jpg) |
| `01 深空/地出.jpg` | NASA/Bill Anders | Public domain | [NASA-Apollo8-Dec24-Earthrise.jpg](https://commons.wikimedia.org/wiki/File:NASA-Apollo8-Dec24-Earthrise.jpg) |
| `01 深空/土星春分.jpg` | NASA / JPL / Space Science Institute | Public domain | [Saturn during Equinox.jpg](https://commons.wikimedia.org/wiki/File:Saturn_during_Equinox.jpg) |
| `01 深空/仙女座星系.jpg` | NASA/JPL-Caltech/K. Gordon (University of Arizona) | Public domain | [Andromeda galaxy Ssc2005-20a1.jpg](https://commons.wikimedia.org/wiki/File:Andromeda_galaxy_Ssc2005-20a1.jpg) |
| `01 深空/创生之柱.jpg` | NASA, ESA, and the Hubble Heritage Team (STScI/AURA) | Public domain | [Pillars of creation 2014 HST WFC3-UVIS full-res.jpg](https://commons.wikimedia.org/wiki/File:Pillars_of_creation_2014_HST_WFC3-UVIS_full-res.jpg) |
| `01 深空/哈勃超深空场.jpg` | NASA and the European Space Agency. | Public domain | [Hubble ultra deep field.jpg](https://commons.wikimedia.org/wiki/File:Hubble_ultra_deep_field.jpg) |
| `02 自然/莫兰湖.jpg` | Gorgo | Public domain | [Moraine Lake 17092005.jpg](https://commons.wikimedia.org/wiki/File:Moraine_Lake_17092005.jpg) |
| `02 自然/大提顿与蛇河.jpg` | Ansel Adams | Public domain | [Adams The Tetons and the Snake River.jpg](https://commons.wikimedia.org/wiki/File:Adams_The_Tetons_and_the_Snake_River.jpg) |
| `02 自然/极光之夜.jpg` | Stefan Stefancik | CC0 1.0 | [Aurora Borealis over Kirkenes, Norway.jpg](https://commons.wikimedia.org/wiki/File:Aurora_Borealis_over_Kirkenes,_Norway.jpg) |
| `02 自然/翡翠海岛.jpg` | Harrison Faux | CC0 1.0 | [Island on Blue Water Surrounded by Mountain.jpg](https://commons.wikimedia.org/wiki/File:Island_on_Blue_Water_Surrounded_by_Mountain.jpg) |
| `02 自然/雾中湖泊.jpg` | Ludde Lorentz luddelorentz | CC0 1.0 | [A lake covered by fog (Unsplash).jpg](https://commons.wikimedia.org/wiki/File:A_lake_covered_by_fog_(Unsplash).jpg) |
| `02 自然/云海之上.jpg` | Alexandre Godreau alexandre_godreau | CC0 1.0 | [Above the clouds part II (Unsplash).jpg](https://commons.wikimedia.org/wiki/File:Above_the_clouds_part_II_(Unsplash).jpg) |
| `02 自然/星空下的山峦.jpg` | Mehmet Kürşat Değer mkd | CC0 1.0 | [A mountain under the stars (Unsplash).jpg](https://commons.wikimedia.org/wiki/File:A_mountain_under_the_stars_(Unsplash).jpg) |
| `02 自然/阿尔卑斯秋色.jpg` | Tommy Rau | CC0 1.0 | [Allgäu alps autumn 2017-10-13.jpg](https://commons.wikimedia.org/wiki/File:Allg%C3%A4u_alps_autumn_2017-10-13.jpg) |
| `02 自然/京都竹林.jpg` | lb0104672 | CC0 1.0 | [Bamboo forest Kyoto.jpg](https://commons.wikimedia.org/wiki/File:Bamboo_forest_Kyoto.jpg) |
| `02 自然/北极狐.jpg` | Jonatan Pie r3dmax | CC0 1.0 | [2 Arctic Foxes, in blue and white morphs, central Iceland (Unsplash).jpg](https://commons.wikimedia.org/wiki/File:2_Arctic_Foxes,_in_blue_and_white_morphs,_central_Iceland_(Unsplash).jpg) |
| `02 自然/日落帆船.jpg` | Johannes Plenio | CC0 1.0 | [Sailboat on water at sunset.jpg](https://commons.wikimedia.org/wiki/File:Sailboat_on_water_at_sunset.jpg) |
| `03 城市/吉隆坡暮色.jpg` | Zukiman Mohamad at Pexels | CC0 1.0 | [Kuala Lumpur Skyline at dusk.jpg](https://commons.wikimedia.org/wiki/File:Kuala_Lumpur_Skyline_at_dusk.jpg) |
| `03 城市/泰晤士河夜色.jpg` | Bill Emrich | CC0 1.0 | [London Eye River Thames Palace of Westminster in 2016.jpg](https://commons.wikimedia.org/wiki/File:London_Eye_River_Thames_Palace_of_Westminster_in_2016.jpg) |
| `03 城市/斯德哥尔摩日落.jpg` | nextvoyage | CC0 1.0 | [Stockholm Sunset.jpg](https://commons.wikimedia.org/wiki/File:Stockholm_Sunset.jpg) |
| `03 城市/巴黎凯旋门.jpg` | Ashley Elena | CC0 1.0 | [Arc De Triomphe, Paris.jpg](https://commons.wikimedia.org/wiki/File:Arc_De_Triomphe,_Paris.jpg) |
| `03 城市/安纳西小镇.jpg` | milivanily | CC0 1.0 | [Annecy France City Alps Town French Architecture.jpg](https://commons.wikimedia.org/wiki/File:Annecy_France_City_Alps_Town_French_Architecture.jpg) |
| `03 城市/首尔建筑.jpg` | Tranmautritam | CC0 1.0 | [Seoul architecture 380707.jpg](https://commons.wikimedia.org/wiki/File:Seoul_architecture_380707.jpg) |
| `04 艺术/星月夜.jpg` | Vincent van Gogh | Public domain | [Vincent van Gogh - Starry Night - Google Art Project.jpg](https://commons.wikimedia.org/wiki/File:Vincent_van_Gogh_-_Starry_Night_-_Google_Art_Project.jpg) |
| `04 艺术/神奈川冲浪里.jpg` | After Katsushika Hokusai | Public domain | [The Great Wave off Kanagawa.jpg](https://commons.wikimedia.org/wiki/File:The_Great_Wave_off_Kanagawa.jpg) |
| `04 艺术/日出印象.jpg` | Claude Monet | Public domain | [Claude Monet, Impression, soleil levant.jpg](https://commons.wikimedia.org/wiki/File:Claude_Monet,_Impression,_soleil_levant.jpg) |
| `04 艺术/戴珍珠耳环的少女.jpg` | Johannes Vermeer | Public domain | [Meisje met de parel.jpg](https://commons.wikimedia.org/wiki/File:Meisje_met_de_parel.jpg) |
| `04 艺术/倒牛奶的女仆.jpg` | Johannes Vermeer | Public domain | [Johannes Vermeer - Het melkmeisje - Google Art Project.jpg](https://commons.wikimedia.org/wiki/File:Johannes_Vermeer_-_Het_melkmeisje_-_Google_Art_Project.jpg) |
| `04 艺术/雾海上的旅人.jpg` | Caspar David Friedrich | Public domain | [Caspar David Friedrich - Wanderer above the sea of fog.jpg](https://commons.wikimedia.org/wiki/File:Caspar_David_Friedrich_-_Wanderer_above_the_sea_of_fog.jpg) |
| `04 艺术/巴别塔.jpg` | Pieter Bruegel the Elder | Public domain | [Pieter Bruegel the Elder - The Tower of Babel (Vienna) - Google Art Project.jpg](https://commons.wikimedia.org/wiki/File:Pieter_Bruegel_the_Elder_-_The_Tower_of_Babel_(Vienna)_-_Google_Art_Project.jpg) |

> 说明：上表仅覆盖截图中出现的演示图片。Imagin 仓库本身不包含这些原图，也不包含演示图库的 SQLite 缓存；如有需要，可使用任意本地图片文件夹复现类似的图库。
