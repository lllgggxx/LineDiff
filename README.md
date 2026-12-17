# LineDiff

**[下载 Windows x64 便携版](https://github.com/lllgggxx/LineDiff/releases/latest/download/LineDiff-Windows-x64.zip)** · [版本说明与 SHA-256](https://github.com/lllgggxx/LineDiff/releases/latest)

解压 ZIP 后双击 `LineDiff.exe` 即可运行，无需安装或编译。对比本地文件无需 Git。查看仓库时，请确保命令行能运行 `git`。当前程序未签名，Windows 可能显示安全提示。

[English](README.en.md) · [使用手册与快捷键](docs/guide.zh-CN.md) · [项目声明](NOTICE.md) · [MIT](LICENSE)

LineDiff 是用 Rust 和 Win32 编写的 Windows x64 本地差异查看器。拖入两个文件就能左右对比，也可以打开 Git 仓库，从整个项目的变更一路看到某行代码。

![双栏对比，左边列出改动文件，右边对齐新旧代码并标出行内差异](docs/images/diff.png)

## 审阅一次改动

1. **先看范围。** 打开仓库后，工作区总览会列出相对 HEAD 改动的文件和增删行数。进入提交历史，选中一条提交即可查看说明、作者和文件清单。
2. **再看代码。** 点文件打开独立标签。用 `F7` 和 `Shift+F7` 跳转差异，按 `Ctrl+K` 折叠未改动的代码。可在双栏和单栏间切换。
3. **追溯变更。** 按 `Ctrl+Shift+H` 在提交记录与改动文件之间切换。选另一条提交时，右侧仍保留当前差异。悬停在文件数旁的短提交号可预览说明，点击可看完整详情。要对比两个版本，在提交记录中固定基准后再选一条提交。

![英文暗色主题中的提交说明与改动文件列表](docs/images/history.png)

中英文界面和明暗主题可随时切换。预览图使用虚构的温度计项目，保留了示例提交的原始语言。

## 从源码运行

在 Windows x64 上安装 Rust stable 的 MSVC 工具链、Visual Studio C++ 生成工具与 Windows SDK。查看仓库还需要能从命令行运行 `git`。在项目根目录用 PowerShell 执行以下命令。

~~~powershell
cargo build --release --locked
.\target\release\linediff.exe .\fixtures\before.c .\fixtures\after.c
~~~

双击 `target\release\linediff.exe` 进入首页。若当前目录是 Git 仓库，也可以运行 `.\target\release\linediff.exe .` 打开工作区总览。

## 文件与隐私

- 中间的箭头只修改内存里的预览。「另存」将所选一侧的完整内容写入新文件。LineDiff 不覆盖原文件，也不暂存或提交改动。
- 语言与主题保存在 `%LOCALAPPDATA%\LineDiff\settings.ini`。最近记录在同目录的 `recent.tsv`，包含路径和 Git 版本信息，可在首页逐条删除或清空。
- Git 模式调用本机 Git，请只打开可信仓库。支持 UTF-8 普通文本，单文件上限 6 MiB、12 万行、每行 32,000 字节。重命名按删除和新增展示。

## 开发与许可

`src/model.rs` 负责读取文件、访问 Git 和计算差异。`src/jobs.rs` 处理后台读取，`src/tabs.rs` 保存各标签状态，`src/view/` 绘制侧栏、总览和首页。测试包含离屏 Win32 界面交互。

~~~powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
~~~

LineDiff 采用 [MIT 许可证](LICENSE)。这是独立项目，与 JetBrains 无隶属关系。详见[项目声明](NOTICE.md)和[第三方许可](THIRD-PARTY-NOTICES.txt)。
