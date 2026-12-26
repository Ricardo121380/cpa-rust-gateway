# Third-party notices / 第三方声明

CPAR is a clean-room Rust implementation informed by public behavior and compatibility references.
Those references are not bundled runtime dependencies.  When source code is directly adapted, its
copyright and license must be preserved in addition to CPAR's own MIT License.

CPAR 是基于公开行为和兼容性参考进行 clean-room Rust 重实现的项目，所列参考项目不是捆绑的运行时
依赖。如果未来直接移植源码，除了 CPAR 自身的 MIT License 外，还必须保留对应上游的版权与许可。

## CLIProxyAPI / CPA

- Source: <https://github.com/router-for-me/CLIProxyAPI>
- Original reference: `v7.2.80`
- Request compatibility mappings: `v7.2.158`, commit `5b2785617d1e7de84a9f4dee599d275a4ccd8999` (`internal/thinking`, request translators; ADR-0125)
- Messages effort extraction: `v8.0.40`, commit `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683` (`internal/thinking/apply.go`, `extractClaudeConfig`; ADR-0126)
- Messages input counting: `v8.0.40`, commit `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683` (`internal/runtime/executor/claude_executor_tokens.go`, `helps/claude_input_tokens.go`; ADR-0127 / #68). Text/tool segment collection is adapted under the MIT notice below.
- Native Gemini wire and text/tool compatibility: commit `62c58a7480f3544d8cf08e7f3aadb1a1192a8949` (`internal/runtime/executor/gemini_executor.go`, `internal/translator/gemini`; ADR-0139). System-reminder and tool-history ordering follow these MIT references; the count envelope follows the Google v1beta schema.
- License: MIT

```text
MIT License

Copyright (c) 2025-2005.9 Luis Pater
Copyright (c) 2025.9-present Router-For.ME

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

The exact upstream notice above is retained from the frozen CPA reference.  Other behavior-reference
projects and their license boundaries are cataloged in
[`docs/00-reference-baseline.md`](docs/00-reference-baseline.md) and
[`docs/04-channel-reference-analysis.md`](docs/04-channel-reference-analysis.md).

上面的版权和许可原文来自冻结的 CPA 参考版本。其他行为参考项目及其许可证边界记录在
[`docs/00-reference-baseline.md`](docs/00-reference-baseline.md) 和
[`docs/04-channel-reference-analysis.md`](docs/04-channel-reference-analysis.md)。

Antigravity Google installed-app registration, Hub identity, Cloud Code envelope and protocol behavior
reference CLIProxyAPI `585f97deac9aa57c700301221fb1a7085e1827cc` under the same MIT notice above.
Ported in `crates/provider-gemini/src/antigravity` and the management Google exchange.
