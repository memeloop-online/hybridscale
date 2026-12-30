# 集群控制台

控制台展示单个集群的签名拓扑、主机审计报告和可选的 Tailnet 测量数据。运维人员可以安排升级批次，下载 JSON 清单。控制台不能在主机上执行命令、批准路由、应用规则或安装版本。已运行 v1.0.1 的主机可直接使用上报脚本和符合要求的现有凭据，无需升级二进制。

## 部署和访问

部署一个控制台副本，在同一个 Pod 内运行 oauth2-proxy 边车容器。下文使用示例域名和地址，部署时请换成自己的服务地址和证书身份。

| 客户端 | 示例目标 | 访问方式 |
| --- | --- | --- |
| 浏览器 | `https://console.example.org/` | HTTPS 入口转发到 oauth2-proxy 的 `4180` 端口。整个站点都需要认证，包括 `/api/status`。 |
| oauth2-proxy | `http://127.0.0.1:8080/` | 仅供 Pod 内部通过 GET 读取页面资源和状态。此监听地址没有认证，不要通过 Service 或 Ingress 暴露。 |
| 主机上报脚本 | `https://inventory.example.org:8443/report` | 通过双向 TLS（mTLS）直连控制台的 `8443` 端口，仅接受 `POST /report`。 |
| 控制台 | `https://inventory.example.org/signed.json` | 通过 mTLS 向现有的[签名拓扑发布服务](delivery.md)发起请求，使用 `443` 端口。 |

此 Pod 对外仅提供代理入口和独立的报告接收端口。限制后者仅允许上报主机访问。前置负载均衡器应透传 TCP，因为控制台核对的是客户端证书，不读取转发头中的身份。示例在同一域名下使用两个端口：`443` 转发给发布服务，`8443` 转发给控制台。控制台不提供签名包下载。

### 控制台进程

从审核过的源码或发行包中保留完整的 `console/` 目录，包括 `VERSION` 和 `public/`。在其上一级目录运行以下命令。[Node.js 24](https://nodejs.org/docs/latest-v24.x/api/typescript.html#type-stripping) 内置 TypeScript 类型擦除，无需安装 npm 依赖或预先转译。

```sh
export HYBRIDSCALE_CLUSTER=lab
export HYBRIDSCALE_BUNDLE=https://inventory.example.org/signed.json
export HYBRIDSCALE_PROMETHEUS=http://prometheus.monitoring.svc:9090
node console/server.ts
```

没有指标采集器时，省略 `HYBRIDSCALE_PROMETHEUS`。集群标识必须与签名内容中的 `cluster` 一致。以只读方式挂载以下文件：

| 文件 | 用途 |
| --- | --- |
| `/client/ca.pem` | 验证发布服务的服务端证书和上报主机的客户端证书所用的 CA 集合。 |
| `/client/client.pem`、`/client/client.key` | 控制台下载签名包时使用的客户端身份。 |
| `/client/public.pem` | 预先固定的 Ed25519 发布验签公钥。签名私钥不放在控制台。 |
| `/tls/tls.crt`、`/tls/tls.key` | 报告接收端的 `inventory.example.org` 服务端证书链和私钥。主机必须信任该证书链。 |

凭据在进程启动时读取，更换挂载的凭据后需重启进程。允许控制台访问发布服务和已启用的 Prometheus。无需 Kubernetes API 凭据。

### Authentik 和 oauth2-proxy

创建专用的 [Authentik OIDC 提供程序](https://docs.goauthentik.io/add-secure-apps/providers/oauth2/)，使用**机密客户端（confidential）**、授权码流程和 PKCE **S256**。将 `https://console.example.org/oauth2/callback` 登记为精确匹配的回调地址。把应用绑定到 `network-operators` 组。通过请求的 profile 作用域在 ID 令牌中提供 `groups` 数组，确认其中的组名与允许访问的组名一致。签发者地址以 OIDC 发现文档为准，保留末尾斜杠。

下列 [oauth2-proxy 参数](https://oauth2-proxy.github.io/oauth2-proxy/configuration/overview/)适用于可信的 HTTPS 入口，入口需覆盖客户端传入的转发头：

```text
--provider=oidc
--oidc-issuer-url=https://id.example.org/application/o/cluster-console/
--redirect-url=https://console.example.org/oauth2/callback
--code-challenge-method=S256
--scope=openid profile email
--email-domain=example.org
--oidc-groups-claim=groups
--allowed-group=network-operators
--http-address=0.0.0.0:4180
--upstream=http://127.0.0.1:8080/
--reverse-proxy=true
--cookie-secure=true
--api-route=^/api/
```

每行是一个完整参数，包含空格的 scope 行也一样。通过 Secret 仅向代理容器注入 `OAUTH2_PROXY_CLIENT_ID`、`OAUTH2_PROXY_CLIENT_SECRET` 和独立的 `OAUTH2_PROXY_COOKIE_SECRET`。站点部署在根路径 `/`，`/oauth2/` 也交给代理处理。验收时确认组内用户可以打开控制台，组外用户被拒绝，未登录访问 `/api/status` 返回 401。页面通过 `/oauth2/start` 重新登录，通过 `/oauth2/sign_out` 结束代理会话。

## 主机上报

将 `console/report.sh` 复制到各 Linux 主机，以有权读取本机审计数据和凭据的身份运行。默认目录 `/etc/hybridscale` 下需有 `verified.json`、`ca.pem`、`client.pem` 和 `client.key`。可通过 `HYBRIDSCALE_DIR` 更换目录。每台主机单独签发客户端证书，证书主题中唯一的 CN 必须同时匹配签名拓扑中的节点名、报告的 `node` 和 `plan.report.node`。多台主机共用的快照下载证书不能用来代表所有主机上报。

如果 systemd 的 `hybridscale-boots.service` 直接运行 `hybridscale boots`，脚本会从生效的 `ExecStart` 读取二进制路径和运行模式。节点名默认取自 `hostname`。可选的第二个参数是 curl 的 `--resolve` 条目，仍会验证 TLS 证书中的主机名。

```sh
HYBRIDSCALE_NODE=east sh console/report.sh \
  https://inventory.example.org:8443/report inventory.example.org:8443:192.0.2.10
```

使用 OpenRC 或通过包装脚本启动时，传入实际的二进制路径、拓扑节点名和已配置的模式（`audit` 或 `apply`）：

```sh
HYBRIDSCALE_BIN=/opt/hybridscale-host/current/hybridscale \
HYBRIDSCALE_NODE=west HYBRIDSCALE_MODE=apply \
sh console/report.sh https://inventory.example.org:8443/report
```

也可通过 `HYBRIDSCALE_ENDPOINT` 和 `HYBRIDSCALE_RESOLVE` 代替位置参数。传入以 `/signed.json` 结尾的地址时，脚本会把后缀替换为 `/report`，**端口保持不变**。上文的分端口部署应明确传入报告地址。用独立的定时器或 cron 调度，例如每五分钟执行一次。同步和应用规则不应依赖上报成功。

即使主机处于应用模式，上报脚本执行的也只是 `--version` 和 `boots --plan`。退出码为 0、2 或 3 时，脚本发送原始 `plan`，包括 `unknown` 发现项。`snapshot_at` 取自同一份已验签文件的 `issued_at`。只有 systemd 应用任务已结束、结果和退出时间可用时，才会提供 `last_apply_ok` 和 `last_apply_at`。没有历史记录不能视为成功。

| 上报响应 | 处理方式 |
| --- | --- |
| `204` | 刷新**主机**页，核对报告接收时间。 |
| `400` 或 `413` | 检查报告结构或请求体是否超过 1 MiB。 |
| `403` | 核对证书 CN、签名拓扑成员和报告中的两处节点名。TLS 握手失败发生在 HTTP 请求之前。 |
| `503` | 恢复有效的签名拓扑，核对时钟后重试。 |

## 主机与数据时效

打开**主机**页，按名称、Tailnet 地址或 Pod 网段搜索，选择 `east`。区分主机版本和控制台版本。查看报告接收时间、快照、对端数、[审计结果](audit.md)和计划变更事务。观测不全也可能导致事务为空。考虑[修复主机规则](source-preservation.md)前，先逐项检查审计结果。

* 控制台验证签名、集群标识、拓扑格式版本和有效期。首次取得有效拓扑前每隔 5 秒重试，之后每隔 30 秒刷新。只有发布时间更新的拓扑才会替换原有数据。首次验签成功前，`/api/status` 返回 503。刷新失败会保留上次的拓扑；拓扑过期后停止接收新报告。
* `received_at` 是服务端收到报告的时间。`snapshot_at` 是拓扑发布时间，不是同步任务运行时间。时间戳均为 Unix 秒。若刚收到的报告显示**快照落后**，检查主机同步任务。若显示**快照较新**，检查控制台的签名包刷新情况。本次发布之前收到的报告也可能已经过时。
* 报告来自主机观测，没有单独的数字签名。每台主机仅在服务端内存中保留最后一份通过检查的报告。节点被移除、Tailnet 地址或 Pod 网段改变时，原报告会被清除。重启后需等待主机重新上报，多个副本之间不共享报告。
* 点击**刷新**只会重新读取状态，不会触发主机审计。两次请求之间，页面上的相对时间仍会更新。请求失败后页面可能继续显示上次成功读取的数据，请核对读取时间后重试。可在页头切换语言。

## Tailnet 路径

在矩阵中选择 `east` 行、`west` 列，查看该方向的数据。反向路径请另看对应单元格。核对采集时间、往返时延（RTT）、丢包率、在线状态和传输方式（`direct`、`peer_relay` 或 `relay`）。在线状态不能证明探测可达或业务连通。请结合[路径诊断](diagnosis.md)和新建的应用连接验证。

配置 Prometheus 后，每次读取状态时，控制台都会向 `/api/v1/query` 发起固定的即时查询。采集器提供的指标及其用途如下：

| 指标 | 用途 |
| --- | --- |
| `tailscale_collector_last_success_timestamp_seconds` | 每个 `instance` 必须有大于零的最近成功采集时间。 |
| `tailscale_self_info`、`tailscale_peer_online` | 将本端和对端的 `ip` 映射到签名拓扑中的 Tailnet 地址。在线状态取值为 0 或 1。 |
| `tailscale_peer_latency_ms`、`tailscale_peer_loss_pct`、`tailscale_peer_path` | 往返时延、丢包百分比，以及值为 1 的当前 `path`。 |

缺少 IP 标签时，按本端的 `source_name` 或 `node_name` 和对端的 `peer_name` 匹配。每个方向采用最近一次采集的数据。控制台不主动发起探测。指标缺失、身份无法匹配或查询失败时，相关字段可能显示**未采集**，不能按零处理。

## 版本升级批次

1. 打开**版本升级**页，输入示例目标版本 `1.1.0`。比较版本时会忽略数字前的前导 `v`。
2. 给 `east` 填写批次名 `pilot`，给 `west` 填写 `second`。使用相同批次名可将多台主机编为一批，清空批次名则将其排除。点击**为未分批主机分组**，可为拓扑中其余未分批的主机各分配一个独立的数字批次。
3. 点击**下载 JSON 清单**，保存 `hybridscale-upgrade.json`。文件记录集群、目标版本、快照时间、状态读取时间、导出时间、批次、拓扑成员状态及最近上报的版本。请按私有基础设施清单保管。
4. 在控制台之外[升级](packaging.md)试点主机。等新报告到达后刷新，核对版本、审计结果和实际流量，再继续下一批。进度统计版本匹配的主机数，旧报告中的匹配版本也可能计入。缺少版本时显示未确认。请复核标记为**不在拓扑中**的分批记录。

升级计划只在当前浏览器内按集群保存目标版本和分批选择。控制台没有共享升级队列。浏览器存储不可用时，请在离开前下载清单。注销不会删除本地计划。
