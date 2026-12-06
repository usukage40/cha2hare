# 测试资产来源与许可

## ZCOOLXiaoWei.ttf

- 上游：ZCOOL XiaoWei（站酷小薇），<https://github.com/googlefonts/zcool-xiaowei>
- 许可：SIL Open Font License 1.1，无保留字体名称，全文见同目录 `OFL.txt`
- 版权：Copyright 2018 The ZCOOL XiaoWei Project Authors
- 处理：用 `fontTools.subset` 保留 core 测试与 `danmaku.jsonl` 涉及的全部字符（372 个），
  丢弃 DSIG 与 hinting，体积 6.3MB → 140KB。`name` 表的版权与许可字符串原样保留。
- 用途：core 量中文文本宽度。弹幕是中文，测试字体必须含 CJK 字形。

## DejaVuSans.ttf

- 上游：DejaVu Fonts，<https://dejavu-fonts.github.io>
- 许可：Bitstream Vera 与 DejaVu 许可（宽松，允许再分发）
- 用途：只有它带 `kern` 表，字距相关的断言必须用它；中文字体都用 GPOS 排版。
