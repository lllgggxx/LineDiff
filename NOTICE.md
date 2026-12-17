# LineDiff 项目声明 / Project notices

Copyright (c) 2026 lllgggxx and LineDiff contributors

## 项目来源

LineDiff 是独立开发的 Windows 文件与 Git 差异查看器，部分代码和文档使用 AI 辅助编写。交互设计参考了 CLion 的差异查看体验。本项目与 JetBrains 无隶属、合作或赞助关系，亦未获其官方认可。JetBrains、CLion 等名称及商标归各自权利人所有。

本项目使用 Rust 和 Win32 自行实现界面与差异绘制，图标由 `build.rs` 生成。仓库不分发 JetBrains 的产品代码、图标或字体。程序可使用本机已有的 JetBrains Mono，缺失时使用 Consolas。预览图的提交记录、作者和文件均来自虚构的测试数据。

## 许可和使用范围

- LineDiff 自有代码和文档采用 [MIT 许可证](LICENSE)。分发软件或其实质性部分时请保留版权及许可声明。软件按原样提供，不附带担保。
- 依赖项各自适用其原有许可。随附的 [第三方声明](THIRD-PARTY-NOTICES.txt) 收录了 `similar`、`unicode-width`、`windows-sys` 与 `windows-link` 的许可文本。
- 请只打开可信的本地仓库。LineDiff 调用系统 Git，Git 的行为可能受到本地配置和过滤器的影响。最近记录可能包含私有路径和提交号，分享截图或报告问题前请先检查并遮盖敏感内容。

## Origin and attribution

LineDiff is an independent Windows file and Git diff viewer. AI tools assisted with parts of the code and documentation. CLion’s diff viewer inspired aspects of the interaction design. JetBrains has no affiliation with this project and does not sponsor or endorse it. All product names and trademarks belong to their respective owners.

The interface and drawing code use Rust and Win32. The build script generates the icon. This repository distributes no JetBrains product code, icons or fonts. LineDiff can use a local copy of JetBrains Mono and falls back to Consolas. The screenshots use fictional commits, authors and files from test fixtures.

## License and scope

- The [MIT License](LICENSE) covers LineDiff’s own code and documentation. Keep the copyright and permission notices when redistributing copies or substantial portions. The software comes without warranty.
- Each dependency retains its own license. [Third-party notices](THIRD-PARTY-NOTICES.txt) include the license texts for `similar`, `unicode-width`, `windows-sys` and `windows-link`.
- Open only trusted local repositories. LineDiff invokes the installed Git client, whose behavior can depend on local configuration and filters. Recent items may contain private paths and revision IDs. Check screenshots and issue reports for sensitive details before sharing.
