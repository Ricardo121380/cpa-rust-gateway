# CPAR 部署指南

简体中文 | [English](deployment-guide.en.md)

本文说明如何在不削弱 Listener、Credential 和 Provider 隔离契约的前提下构建、部署、升级和回滚
CPAR。内容以 2026-09-02 的仓库状态为基线。

配置发布和独立控制台入口于2026-11-03更新。控制台构建、管理员初始化和运行方式见
[控制台说明](../web/console/README.md)；既有平台资格仍按各自受测记录理解。

<a id="self-host-release"></a>
## 普通用户如何安装带 WebUI 的 CPAR

**截至 2026-11-04**，维护者已在新加坡 Oracle ARM64 实例跑通网关、控制台和 HTTPS 登录。仓库的 [Releases](https://github.com/Ricardo121380/cpa-rust-gateway/releases) 尚无可供用户下载的正式版本。现有双架构工作流产出限时保留的维护者制品。当前自建要分别按本文第 3、4 节和[控制台运行说明](../web/console/README.md)准备网关、六份凭据、管理员账号和前端。

**首发交付方案。** 默认支持使用 systemd、glibc 的 Linux 服务器。按服务器的 `uname -m` 选择 x86_64 或 aarch64 的签名安装包。每个包包含同一标签构建的网关、预构建 WebUI、同源代理、两份 systemd unit、安装器和第三方许可说明。安装器检查兼容的 Node.js 运行时及其路径，Release 说明列出实测发行版、架构和 Node 版本。用户机器无需 Rust、前端构建工具或已有的 CPAR 服务器。

| 用户操作 | 安装器或产品应交付的结果 |
|---|---|
| 1. 从目标版本的 GitHub Release 取对应架构的安装包、签名和校验材料 | 按发布说明核对签名者仓库、工作流及标签，然后核对归档摘要。在执行包内程序前完成验证 |
| 2. 在新服务器解包并执行随包的 `sudo ./install.sh install`（拟定接口） | 校验架构、依赖、端口及目录，创建服务账号、独立状态目录和六份随机凭据。以服务账号执行一次 `gateway admin-login init`，安全交付权限为 0600 的首次密码文件。安装器仅输出登录地址、用户名、密码文件位置和健康检查结果 |
| 3. 打开自己的 WebUI 并登录 | 默认入口为服务器回环的 `http://127.0.0.1:8790/admin-ui/`。远程首次设置可用 `ssh -L 8790:127.0.0.1:8790 用户@服务器`；可选域名采用经过同源与 CSRF 验证的 [HTTPS 站点配置](reports/commandcode-production-20261104.md#生产-webui-的公网-https-入口)。首次登录改密，再登录后出现创建首个配置的引导 |
| 4. 接入自己的上游，发出第一条请求 | 在空草稿中设置上游地址、上游凭据、模型、路由和访问组，验证并发布，签发本机实例的客户端 Key。客户端使用自己的 CPAR 数据面地址和该 Key 验证模型列表与推理；面板记录本机产生的请求 |
| 5. 升级或恢复 | 升级识别现有状态、密钥、管理员和端口，在停写或一致性备份完成后切换版本并检查服务。失败时按数据库兼容性选择回退程序或恢复匹配的升级前状态和密钥；保全切换后产生的数据，明确恢复点 |

**维护者的发版顺序与验收**

1. 扩展[现有构建工作流](../.github/workflows/release-artifact.yml)与归档验证清单，将正式前端和安装器纳入同一签名范围，核对 WebUI 第三方组件的再分发许可。包内排除示例数据库、测试账号、上游 Key、初始密码、mock 资源与维护者域名配置。
2. 实现上述安装与升级入口，区分空目录、完整旧安装和部分初始化三种状态。重复执行保留原密钥和账号；遇到不完整状态时说明恢复步骤。为自有域名提供允许的站点模版，管理端口始终只监听回环。
3. 在全新的 x86_64 和 aarch64 Linux 主机各验一次。覆盖下载验签、安装、首次改密、空首页、接入自有测试上游、鉴权失败、重启、重复安装、带非空数据升级和恢复；记录版本、发行版、架构、服务及浏览器结果。远程域名模式另验匿名、跨源和缺 CSRF 的拒绝行为。
4. 两个架构均通过后，在同一标签发布长期可下载的 GitHub Release 资产、摘要、签名、依赖清单与简明安装说明。从公开下载入口复跑后，将 README 入口改成正式下载页。

## 1. 系统与架构支持矩阵

| 平台 | 原生源码构建 | 容器 | 建议用途 | 状态 |
|---|---:|---:|---|---|
| Linux x86-64，glibc | 支持 | `linux/amd64` | 生产/社区自托管 | 已有 release workflow 与 systemd envelope |
| Linux AArch64，glibc | 支持 | `linux/arm64` | 生产/社区自托管 | 已有原生 ARM64 release runner |
| macOS Apple Silicon | 支持 | Docker Desktop host mode 不是已审查生产路径 | 开发、本机评估 | 本地构建/Gate 已使用 |
| macOS Intel | 固定 toolchain 预期可构建 | 不是已审查生产路径 | 仅开发 | 当前无公开 release artifact |
| Windows | 使用 WSL2 | 仅 Docker/WSL2 开发 | 开发/评估 | 无原生 Windows Service 契约 |
| Alpine/musl | 当前不支持 | 无 Alpine runtime | 无 | 需要独立依赖与 toolchain 审计 |
| ARMv7/32-bit | 当前不支持 | 无镜像 | 无 | 需要独立架构和 atomic-width 审计 |
| Kubernetes | 可以容器化，但没有已审查 manifest/operator | 非开箱即用 | 后续 | 需要独立 Listener/Secret/Persistence 契约 |

签名私有 release workflow 目前只识别 `x86_64-unknown-linux-gnu` 和
`aarch64-unknown-linux-gnu`。musl、ARMv7、Windows、Kubernetes 在构建、运行时、Secret、持久化和
回滚路径完成独立验收前，不应宣称为正式支持。

## 2. 选择部署方式

- 单机 Linux 且可使用 host networking/bind mount 时，使用 **Docker/Compose**；
- 需要当前最完整的主机 hardening 与 `LoadCredential=` 时，使用 **原生 systemd**；
- Linux/macOS 开发或隔离评估，使用 **原生前台构建**；
- 获得授权的 Maintainer 可以使用 **签名私有 artifact workflow**，但它不是公开下载渠道。

根目录 `Dockerfile` 是签名 release 的 runtime envelope，要求先提供已验证、名为 `gateway` 的
binary。社区从源码构建镜像应使用 `deploy/docker/Dockerfile`。

在本文档快照时，Compose 文件已通过静态配置验证，但编写文档的 Mac 没有运行 Docker daemon。
因此源码镜像的 Build/Run 路径只是有边界的部署说明，不应被表述为本机已经完成的 Smoke Test；将
社区镜像视为生产可用前，应在原生 Linux amd64 和 arm64 Builder 上分别实际构建并运行验证。

## 3. 所有部署方式共用的安全要求

### 3.1 Listener

CPAR 只接受 loopback listener，且数据面与管理面必须是两个不同的非零地址：

```text
gateway serve \
  --data-listen 127.0.0.1:18180 \
  --management-listen 127.0.0.1:18181 \
  --state-dir /var/lib/cpa-rust-gateway \
  --credential-dir /run/cpa-rust-gateway-credentials
```

- TLS 反向代理只能连接 `127.0.0.1:18180`；
- 绝不能把 `127.0.0.1:18181` 暴露给公网 Load Balancer、Caddy Site、Docker `ports:` 或防火墙规则；
- 远程管理请使用带认证的 SSH Tunnel。

### 3.2 Bootstrap Credential

必须创建六个直接普通文件。符号链接、目录、Special File、空值、超限值或错误长度都会被拒绝。

| 文件名 | 要求 |
|---|---|
| `management-key` | 以 `mgmt_` 开头的 ASCII，总长度 32–512 字节 |
| `management-csrf` | 独立、以 `csrf_` 开头的 ASCII，总长度 32–512 字节 |
| `master-key` | 恰好 32 个随机原始字节 |
| `backup-key` | 恰好 32 个随机原始字节 |
| `client-key-pepper` | 恰好 32 个随机原始字节 |
| `grok-build-cache-key` | 恰好 32 个随机原始字节；仅用于租户隔离的 Grok Build Prompt Cache Identity |

以下命令仅用于首次创建全新实例。先确认目标凭据目录尚不存在。已有实例或部分初始化的目录须保留原密钥并按备份恢复流程处理。

```bash
sudo install -d -o root -g root -m 0700 /etc/cpa-rust-gateway/credentials
sudo sh -c 'umask 077; printf "mgmt_%s" "$(openssl rand -hex 32)" > /etc/cpa-rust-gateway/credentials/management-key'
sudo sh -c 'umask 077; printf "csrf_%s" "$(openssl rand -hex 32)" > /etc/cpa-rust-gateway/credentials/management-csrf'
sudo sh -c 'umask 077; openssl rand -out /etc/cpa-rust-gateway/credentials/master-key 32'
sudo sh -c 'umask 077; openssl rand -out /etc/cpa-rust-gateway/credentials/backup-key 32'
sudo sh -c 'umask 077; openssl rand -out /etc/cpa-rust-gateway/credentials/client-key-pepper 32'
sudo sh -c 'umask 077; openssl rand -out /etc/cpa-rust-gateway/credentials/grok-build-cache-key 32'
```

Key Material 与 SQLite State 必须分别备份：没有匹配 Key Ring 的数据库备份无法打开加密 Credential；
只有 Key 没有数据库也不是完整运行时备份。不要把值写入 Compose、环境变量、命令行参数、镜像或 Git。

### 3.3 State

可写 State Directory 至少包含：

- `control.sqlite3`：控制面、加密 Credential、事件和运维状态；
- `admin-auth.sqlite3`：启用管理员账号登录时的密码哈希及账号状态；
- `backups/`：已审查的 Backup Artifact；
- 执行 Restore Staging 时的 `restore-target.sqlite3`。

一个 State Directory 只能由一个进程使用。应放在可靠的本地持久化文件系统上；执行在线备份时需要
按 SQLite 规则处理数据库/WAL/SHM，并在操作者控制的流程中同时保护外部 Key。

## 4. 原生源码构建

### 4.1 Linux 依赖

Debian/Ubuntu 示例：

```bash
sudo apt-get update
sudo apt-get install --yes \
  build-essential ca-certificates clang cmake curl git libclang-dev libssl-dev \
  pkg-config ripgrep
```

安装固定 Rust Toolchain。后端构建不再需要 Node/npm。

全新主机先从 rustup 官方 bootstrap 安装 `rustup`，再安装固定 Toolchain：

```bash
command -v rustup >/dev/null || \
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error \
    https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
source "$HOME/.cargo/env"
```

### 4.2 编译固定 Revision

```bash
git clone https://github.com/Ricardo121380/cpa-rust-gateway.git
cd cpa-rust-gateway
git checkout <TAG_OR_COMMIT>

rustup toolchain install 1.97.1 --profile minimal --component rustfmt --component clippy

export GATEWAY_RELEASE_REVISION="$(git rev-parse HEAD)"
export GATEWAY_RELEASE_RUST_VERSION=1.97.1
export GATEWAY_RELEASE_TARGET="$(rustc +1.97.1 -vV | awk '/^host:/ {print $2}')"
CARGO_INCREMENTAL=0 cargo +1.97.1 build --locked --release --package gateway

./target/release/gateway --help
```

Rust Build 只构建后端。旧 Prism 已移除，管理 API 及其 OpenAPI 契约继续保留。

### 4.3 本地 Smoke Test

仓库提供 synthetic、loopback-only Smoke Test：

```bash
./scripts/test-p12-02-serve.sh
```

它会创建临时 synthetic key，启动两个 Listener，检查 `/healthz`、管理面隔离和旧 UI 路由的404，然后删除
临时状态；不会访问真实 Provider。

## 5. Docker 源码构建

### 5.1 构建当前宿主架构

```bash
docker buildx build \
  --file deploy/docker/Dockerfile \
  --build-arg CPAR_REVISION="$(git rev-parse HEAD)" \
  --build-arg CPAR_VERSION=source \
  --load \
  --tag cpar:local \
  .
```

这是社区/源码镜像，不继承私有 release workflow 的 Sigstore Signature、SBOM 或不可变 Receipt。

### 5.2 多架构镜像

BuildKit Builder 能执行两个平台时：

```bash
docker buildx build \
  --file deploy/docker/Dockerfile \
  --platform linux/amd64,linux/arm64 \
  --build-arg CPAR_REVISION="$(git rev-parse HEAD)" \
  --build-arg CPAR_VERSION=source \
  --output type=oci,dest=cpar-source.oci.tar \
  .
```

优先使用原生 Builder。QEMU/Emulation 可以构建社区镜像，但不等于项目签名 Release 的证据强度；
正式流程会在每个架构的原生 Runner 上构建并执行 Smoke Test。

### 5.3 准备宿主目录

Runtime Image 使用数字 UID/GID `65532`。State Mount 必须对该身份可写；Credential Mount 必须可读、
可遍历但不可写。

```bash
sudo install -d -o 65532 -g 65532 -m 0700 /srv/cpar/state
sudo install -d -o 65532 -g 65532 -m 0500 /srv/cpar/credentials
# 安全创建六个文件后：
sudo chown 65532:65532 /srv/cpar/credentials/*
sudo chmod 0400 /srv/cpar/credentials/*
```

### 5.4 Linux Docker 运行

```bash
docker run -d --name cpar \
  --restart unless-stopped \
  --network host \
  --read-only \
  --user 65532:65532 \
  --cap-drop ALL \
  --security-opt no-new-privileges:true \
  --memory 768m --cpus 2 --pids-limit 512 \
  --ulimit nofile=65536:65536 \
  --tmpfs /tmp:rw,noexec,nosuid,nodev,size=16m \
  --mount type=bind,src=/srv/cpar/state,dst=/var/lib/cpa-rust-gateway \
  --mount type=bind,src=/srv/cpar/credentials,dst=/run/cpar-credentials,readonly \
  cpar:local serve \
  --data-listen 127.0.0.1:18180 \
  --management-listen 127.0.0.1:18181 \
  --state-dir /var/lib/cpa-rust-gateway \
  --credential-dir /run/cpar-credentials

curl --noproxy '*' --fail http://127.0.0.1:18180/healthz
```

因为 CPAR 有意只绑定容器 loopback，所以 Linux 必须使用 Host Networking。Bridge Mode 的
`-p 18180:18180` 无法访问容器内 `127.0.0.1`。Docker Desktop Host Networking 不是已审查生产路径。

## 6. Docker Compose

```bash
export CPAR_IMAGE=cpar:local
export CPAR_STATE_DIR=/srv/cpar/state
export CPAR_CREDENTIAL_DIR=/srv/cpar/credentials
export CPAR_REVISION="$(git rev-parse HEAD)"
export CPAR_VERSION=source

docker compose -f deploy/docker/compose.yml config
docker compose -f deploy/docker/compose.yml up -d --build
curl --noproxy '*' --fail http://127.0.0.1:18180/healthz
```

Compose 有意不包含 `ports:`，且因为 `network_mode: host` 仅支持 Linux。它使用 Read-only Root FS、
删除 Capability、设置资源限制，并分别挂载 State 与 Credential。`docker compose down -v` 不会备份
或删除这些 Bind Mount；显式删除或覆盖 `CPAR_STATE_DIR` 才是破坏性操作。

## 7. 原生 Linux + systemd

### 7.1 安装 Binary 与账号

```bash
sudo groupadd --system cpa-gateway 2>/dev/null || true
sudo useradd --system --gid cpa-gateway --home-dir /var/lib/cpa-rust-gateway \
  --shell /usr/sbin/nologin cpa-gateway 2>/dev/null || true

revision="$(git rev-parse HEAD)"
sudo install -d -o root -g root -m 0755 "/opt/cpa-rust-gateway/releases/$revision"
sudo install -o root -g root -m 0755 target/release/gateway \
  "/opt/cpa-rust-gateway/releases/$revision/gateway"
sudo ln -sfn "/opt/cpa-rust-gateway/releases/$revision" /opt/cpa-rust-gateway/current
```

按前文创建 root-owned Credential，再安装和验证已审查 Unit：

```bash
ruby scripts/check-p12-02-systemd-unit.rb
sudo install -o root -g root -m 0644 deploy/systemd/cpa-rust-gateway.service \
  /etc/systemd/system/cpa-rust-gateway.service
sudo systemd-analyze verify /etc/systemd/system/cpa-rust-gateway.service
sudo systemctl daemon-reload
sudo systemctl enable --now cpa-rust-gateway
sudo systemctl status cpa-rust-gateway --no-pager
curl --noproxy '*' --fail http://127.0.0.1:18180/healthz
```

Unit 会创建 State/Runtime/Log Directory，通过 systemd 只读 Credential Directory 传入 Key，在无
Capability 身份下运行，并应用文件系统、Kernel 和 Syscall Hardening。

## 8. 首次启动与配置

空数据库也可能通过 `/healthz`，但在操作者完成以下步骤前无法推理：

1. 通过 loopback Management API 或本地 CLI 管理配置；
2. 创建 Draft Config Version；
3. 配置 Egress Policy、Upstream、Endpoint、Credential 与 Exact Binding；
4. 创建 Public Model、Route/Candidate、Access Group 和 Client Key；
5. Validate 并 Publish Config Version；
6. 管理 HTTP API 发布成功时采用新运行代；离线 CLI 发布需要重新启动进程以采用配置；
7. 先验证 `/v1/models`，再对目标 Provider/Channel 做一次有界请求。

远程管理必须使用 Tunnel，而不是公开管理端口：

```bash
ssh -L 18181:127.0.0.1:18181 operator@your-server
```

然后通过 `http://127.0.0.1:18181/admin/` 下的受保护 API 操作。`web/console` 提供独立管理页面及同源代理；
按[运行说明](../web/console/README.md)启动后，将远端8790转发到本机同一端口，访问`http://127.0.0.1:8790/admin-ui/`。
网关本身继续对旧UI路由返回404。详细资源顺序、Opaque ID 台账、Canary 和
Rollback 规则见 `docs/p12-rollout-runbook.md`。

## 9. 反向代理与 TLS

使用 Caddy、Nginx 或其他已审查反向代理终止 TLS，并且只代理数据面。仓库 `deploy/caddy` 是带
占位域名的模板，不是可直接复制的生产配置。

关键边界：

- 不得代理管理端口 `18181`；
- 禁止改变 SSE Framing 的响应 Buffer/Compression；
- 不要把全局 Caddy `servers` Timeout 影响到其他站点；
- 保留 WebSocket Upgrade Header；
- 显式配置 Upstream Connect/Header/Idle Timeout；
- 切流前分别验证 `/healthz`、JSON、SSE、WebSocket。

## 10. 升级、备份与回滚

1. 记录当前 Binary SHA、Config Version、Database Schema 与 Key Version；
2. 创建文件系统/SQLite 一致的备份与 Hash Receipt，Key Material 单独备份；
3. 构建、验证 Successor Revision，不立即替换 `current`；
4. 停止 CPAR，保留旧 Database，切换 `current` Symlink 或 Image Digest，再启动；
5. 检查 `/healthz`、Management Preflight、`/v1/models` 和一次有界 Canary；
6. 验收失败时停止 Successor，恢复旧 Binary/Image 和兼容 Database，并验证 Rollback Receipt。

没有匹配 Migration/Restore Contract 时，不要跨不可逆 Schema/Key 变更降级。Management Restore 会
写入 `restore-target.sqlite3`，不会静默覆盖 Live Database。

## 11. 签名私有 Release Artifact

`.github/workflows/release-artifact.yml` 需要手动触发，当前为 Linux amd64/arm64 生成保留 14 天的
私有 Artifact。每个 Bundle 包含 Binary、OCI Archive、CycloneDX SBOM、Manifest、Sigstore Bundle
和 Receipt；它不会发布 GHCR 或 GitHub Release。

导入前，必须根据预期身份验证解压后的 Artifact Bundle：

```bash
ruby scripts/p12-release-artifact.rb verify \
  --artifact-dir <EXTRACTED_ARTIFACT_DIR> \
  --revision <EXACT_40_CHARACTER_SHA> \
  --rust-toolchain 1.97.1 \
  --target <x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu> \
  --version 0.1.0 \
  --require-signature \
  --require-receipt

ruby scripts/p12-release-artifact.rb inspect-oci \
  --artifact-dir <EXTRACTED_ARTIFACT_DIR> \
  --revision <EXACT_40_CHARACTER_SHA> \
  --rust-toolchain 1.97.1 \
  --target <x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu> \
  --version 0.1.0
```

Ruby verifier 会检查封闭文件集合、摘要、Build Metadata、架构、OCI Layout、SBOM 和 Receipt。
`--require-signature` 会要求 Sigstore 文件存在且被 Receipt 摘要覆盖，但它本身**不会**执行密码学
签名验证。安装 Cosign 后，必须再使用 Artifact 之外预先固定的身份独立验证 Manifest：

```bash
cosign verify-blob \
  --bundle <EXTRACTED_ARTIFACT_DIR>/artifact-manifest.sigstore.json \
  --certificate-identity \
    'https://github.com/Ricardo121380/cpa-rust-gateway/.github/workflows/release-artifact.yml@<EXPECTED_REF>' \
  --certificate-oidc-issuer 'https://token.actions.githubusercontent.com' \
  <EXTRACTED_ARTIFACT_DIR>/artifact-manifest.json
```

必须把 `<EXPECTED_REF>` 替换为从独立可信来源确定的 Release Ref。不能仅因为下载包内的
`signing-identity.json` 声称某个身份就接受它，否则攻击者可以同时选择 Artifact 和所谓的信任根。

正式 `gateway-image.oci.tar` 是 OCI Archive，不是 Docker Archive。使用 OCI 工具导入，例如：

```bash
skopeo copy \
  oci-archive:gateway-image.oci.tar \
  docker-daemon:cpa-rust-gateway:<REVISION>
```

`docker load` 只适用于 Docker Archive，不适用于正式 OCI Layout。使用前必须同时完成结构/摘要
验证与独立 Cosign 验证。

## 12. OAuth 自动续期与回滚

当活动 Config Version 包含 CPAR 已支持的 refreshable OAuth 渠道时，`gateway serve` 会在编译服务
账号池前执行一次有界 catch-up，并在两个 listener 成功绑定后启动每分钟一次的后台检查。当前生产
组合覆盖 Grok Build native OAuth 与 exact official Codex OAuth；静态 API Key、Grok Console/Web 的
SSO Cookie 不会被当作 OAuth 刷新。

运维时只检查脱敏计数与状态：`claimed`、`succeeded`、`backed_off`、`reauth_required`、
`runtime_replaced`。日志不应出现 access/refresh token、账号身份或 Provider response body。
Codex 刷新失败不得每分钟无界请求：当前 worker 使用 `1/2/4/.../60` 分钟的进程内指数退避，
刷新成功后立即清除。
`reauth_required` 表示已保存的 refresh grant 不能继续自动恢复，此时停止租用该 Credential，并由
operator/Autoreg 完成交互重新授权；普通日常续期不依赖 Autoreg 服务在线。

升级前必须同时保留旧 binary symlink 和经过 `quick_check`/foreign-key 检查的 SQLite preimage。
启动 catch-up 可能在 listener 绑定前旋转加密 Credential；如果新进程启动失败且已经发生 rotation，
回滚时必须同时恢复数据库 preimage 与旧 binary，不能只切回旧可执行文件。当前请求持有的 lease 会
完成在旧 secret revision 上，只有后续 lease 才观察到原子替换后的 material。

新增 refreshable Provider 时，必须先实现 exact Provider/channel executor、egress、CAS/backoff 和
重启测试；禁止仅凭 `oauth_json` 标签或 JSON 外形复用 Codex/Grok refresh 协议。

## 13. 动态模型目录运维

P13-15C/D 按活动 Config Version、Endpoint 和 Credential 把成功目录保存在 `control.sqlite3`。
当前自动 source 是 Grok Build 与 official Codex。启动时先物化最后一次持久化成功；两个 listener
绑定后立即执行一次 worker，之后每小时检查。只有目标从未成功或已经超过 24 小时刷新截止时间时才
会产生 Provider 请求。

客户端权威来源是经过认证的 `GET /v1/models`。不能从账号套餐生成 model ID，也不能把某次观测到
的列表复制成反向代理或前端常量。使用受保护的 `GET /admin/catalog/status` 查看 exact target 的
freshness、成功版本、是否应刷新、保留数量和安全失败分类。Stale 仍可服务；Expired 不会产生可租用
的动态 Route。瞬时失败保留最后成功，删除模型必须连续三次成功遗漏且隔离至少 24 小时。

升级后应验证一次授权模型列表，再使用新物化的 exact ID 执行一次有界 Responses 请求。需要回滚时，
必须同时恢复旧 executable 和匹配的 SQLite preimage：migration 0021 状态与编译出的运行时 snapshot
属于同一部署世代。不得为了读取目录诊断而把管理 listener 暴露到公网。

## 14. 故障排查

| 现象 | 检查项 |
|---|---|
| `/admin-ui/` 返回 404 | 网关不提供UI；确认独立控制台已构建/启动，并通过8790的同端口SSH tunnel访问。 |
| 容器启动但宿主无法连接 | 确认 Linux `--network host`；Bridge `ports:` 与 loopback-only bind 不兼容。 |
| Credential 被拒绝 | 检查精确文件名、普通文件、大小/前缀、Permission 且不能是 Symlink。 |
| `/healthz` 正常但不能推理 | Publish完整Config Version、签发Client Key，验证运行代采用及授权模型；离线CLI发布后重启。 |
| Management 返回 not found | 检查 Management Key、loopback peer/origin 和精确 Config Version Header。 |
| 预期上游模型缺失 | 检查 exact Endpoint/Credential 的受保护 catalog freshness/failure；不要添加前端常量。 |
| SSE 被缓冲 | 禁止 Proxy Buffer/Compression，并检查 Idle/Read Timeout。 |
| Cursor/Revision 冲突 | 从第一页重新执行有界读取，或重新读取当前 ETag/Revision。 |
| Restore 后数据库无法解密 | 恢复匹配的外部 Master/Backup Key；不要猜测或直接替换 Key。 |

## 15. 明确不在本文授权范围内的事项

本文不授权真实 Provider Probe、账号注册、Autoreg、公开管理面、交互 Credential reauth/账号修复、
生产 Grok Web Clearance、Kubernetes 或未支持架构。已导入且已支持的 OAuth 日常自动续期属于正常
CPAR runtime，不等于授权注册新账号或修复被撤销的 refresh grant。

## Antigravity 渠道

参见 [Google 授权与原生接入](support/antigravity.md)：控制台草稿接入、固定 project 发现、自动刷新及验证范围。两个动作前缀均使用 `/v1internal`，不要把带冒号的动作填入通用端点路径字段。
