# 测试资产来源与许可

## ZCOOLXiaoWei.ttf

- 上游：ZCOOL XiaoWei（站酷小薇），<https://github.com/googlefonts/zcool-xiaowei>
- 许可：SIL Open Font License 1.1，无保留字体名称，全文见同目录 `OFL.txt`
- 版权：Copyright 2018 The ZCOOL XiaoWei Project Authors
- 处理：用 `fontTools.subset` 保留 core 测试涉及的字符（372 个），
  丢弃 DSIG 与 hinting，体积 6.3MB → 140KB。`name` 表的版权与许可字符串原样保留。
- 用途：core 量中文文本宽度。注意这是子集字体，缺日文假名等字形，
  渲染日文数据会出豆腐块；那类验证请换系统完整字体。

## DejaVuSans.ttf

- 上游：DejaVu Fonts，<https://dejavu-fonts.github.io>
- 许可：Bitstream Vera 许可与 Arev 许可，允许再分发，全文见同目录 `LICENSE-DejaVu.txt`
- 版权：Copyright (c) 2003 Bitstream, Inc.；Copyright (c) 2006 Tavmjong Bah
- 用途：只有它带 `kern` 表，字距相关的断言必须用它；中文字体都用 GPOS 排版。
- 注意：许可要求版权与免责声明随字体副本分发，改动本字体时须连带这份文件，
  Bitstream 与 Vera 两个名称只能用于未修改的原字体。

## live_chat.jsonl

- 来源：某场日文 YouTube 直播回放的聊天记录，经 `yt-dlp --write-subs --sub-langs live_chat`
  抓取后取样。
- 去敏：账号名已剔除，频道名替换为占位；频道 ID 换成同一占位，视频 ID 与
  `openEngagementPanelCommand` 的 `params` 一并清空，正文与其余字段保持原样。
- 取样：保留每种 renderer 的首条，再按时间轴均匀抽取，共 124 行；剔除与解析无关的追踪字段
  与多余缩略图，原始 8.3MB 压到 72KB。
- 覆盖：`liveChatTextMessageRenderer`、`liveChatPaidMessageRenderer`、
  `liveChatMembershipItemRenderer`、`liveChatPlaceholderItemRenderer`、
  `liveChatViewerEngagementMessageRenderer` 五类，均由真实数据得来。
- 用途：验证 YouTube 回放解析。注意这是真实弹幕，不是构造的边界用例，不要往里加假数据。

## danmaku_real.jsonl

- 来源：与 `live_chat.jsonl` 同一场直播，经 `live_chat.jsonl` 的同类解析转成 core 的run序列，
  只保留 `at_ms`/`runs`/`id`，时间取前 180 秒，共 534 条。
- 去敏：表情 run 里的频道 ID 前缀已换成占位，正文不变。
- 分布：与真实直播一致，中位数 3 条/秒、p90 6 条/秒、峰值 48 条/秒，
  含 246 条带表情的消息。
- 用途：core 布局的 golden 基准与容量验证。刻意保留真实密度，
  以便暴露默认几何下的丢帧比例，不要削减消息数量。
