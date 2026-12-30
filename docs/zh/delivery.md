# 分发签名拓扑

把三项职责分开。发布端读取最新的 NodeList，生成拓扑并签名。传输端分发签名后的 JSON，不分发原始节点清单。每台主机自行验签并管理本地存储。不要把 Kubernetes 凭据或签名私钥放在这些主机上。

## 发布

以 `east` 和 `west` 为例，打开发布包中的 `examples/policy.json`，把示例地址换成已批准的值，另存为 `policy.json`。两台主机共用**同一份**签名包。`demo` 是集群标识，不是节点名。示例假设 `hybridscale` 位于 `PATH` 中。

为发布端授予核心 API 组中 `nodes` 资源的 `list` 权限，提供审核过的策略和专用的 Ed25519 PKCS#8 PEM 签名私钥。私钥不要放进 Git。通过经过身份认证的接入流程，在各主机上固定对应的 SubjectPublicKeyInfo PEM 公钥。每个集群使用不同的标识。在私有工作目录中运行：

```sh
set -eu
umask 077
kubectl get nodes -o json > nodes.new
hybridscale publish --inventory nodes.new --policy policy.json \
  --cluster demo --signing-key private.pem --ttl-seconds 3600 > signed.new
mv signed.new signed.json
```

每次成功采集都要重新生成清单文件。文件修改时间就是采集时间，以 Unix 秒计；不要把旧清单复制到新文件里。各端时钟要同步。清单不完整、缺少已批准的节点或清单过期都会导致发布失败。每个集群只用一个发布端，不同版本清单的采集时间至少间隔一秒。

## 主机接入与刷新

公钥、本地存储及其父目录都由本机运维人员控制。下载时只写入独立的接收目录，例如通过双向认证的 HTTPS 下载。签名能验证来源，但不能保密。签名包和本地存储都含有私有网络地址。

```sh
hybridscale sync --bundle /run/hybridscale/signed.json --cluster demo \
  --public-key /etc/hybridscale/public.pem --node east \
  --store /etc/hybridscale/verified.json &&
  hybridscale boots --topology /etc/hybridscale/verified.json --node east --plan
```

首次安装时，`sync` 的摘要应类似下例。时间戳仅演示 Unix 秒数，请勿照搬：

```json
{"changed":true,"issued_at":1800000000,"expires_at":1800003600,"nodes":2}
```

在 `west` 上重复操作，把**两处** `--node` 都改为 `west`。在任一主机上用同一份仍有效的签名包再次执行 `sync`，会得到 `changed: false`。主机状态符合预期时，计划中有一个对端，`report.findings` 为空，`transaction: null`。同步失败时，`&&` 会跳过计划检查。请先按[刷新失败的处理步骤](support.md)排查，别把旧审计结果当成最新结果。

`sync` 验证签名覆盖的字节、集群标识、有效期和本机的 tailnet 身份。它拒绝更早的快照，也拒绝时间戳相同但内容冲突的快照。程序将时间戳和拓扑写入同一文件，刷盘后通过重命名一起安装。重复安装相同且仍有效的快照不会改写存储。

定期刷新任务要与主机审计或规则修复定时器分开。Boots 信任**已经安装的本地文件**，切勿授予下载程序写入该存储的权限。首次安装必须成功同步一次。发布端不可用或下载的签名包过期时，最后一份有效拓扑仍会继续使用，重启后也一样。过期时间限制新安装，不决定现有网络规则的寿命。请监控刷新失败和返回的 `expires_at`，并设置告警。发布新快照后即可恢复正常更新。

轮换签名密钥时，通过同一条可信接入渠道部署新的验签公钥，再发布更新的快照并确认同步成功。轮换期间保留现有本地存储。
