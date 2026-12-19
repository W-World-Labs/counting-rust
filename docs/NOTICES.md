# 第三方来源

MIT 覆盖本项目自有代码。以下依赖和数据各自保留原许可。

- IP Geolocation by [DB-IP](https://db-ip.com/)。src/shared/networks.json 是基于 ASN Lite 整理的网络类别推断表，经过分类及精简，按 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) 标注。Country Lite 与 ASN Lite 原始数据库不随包提供。使用时保留页面署名。
- 可选更新脚本读取 [ip2region](https://github.com/lionsoul2014/ip2region)（[许可](ip2region.license)）、[X4BNet](https://github.com/X4BNet/lists_vpn)（[许可](X4BNet.license)）、[monosans](https://github.com/monosans/proxy-list)（[许可](monosans.license)）和 [Apple 中继出口](https://mask-api.icloud.com/egress-ip-ranges.csv)。以上数据未随包提供。
- 可选地图构建脚本适配 [Natural Earth](https://www.naturalearthdata.com/) 和[阿里云 DataV](https://datav.aliyun.com/portal/school/atlas/area_selector) 格式。未附底图、边界文件或其生成物。安装前请独立确认使用和再分发条件。

Rust 依赖版本以 Cargo.lock 为准，许可证见相应 crate 元数据。包内不含编译产物。
