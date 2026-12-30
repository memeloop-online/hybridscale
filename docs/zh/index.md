# Hybridscale

Hybridscale 用于在 Kubernetes 节点之间保留 Pod 的源 IP。节点之间通过 Tailscale 互联，集群继续使用原有的网络插件。

例如，主机出口的 `MASQUERADE` 规则会把匹配的 Pod 源地址替换成隧道接口地址。这样，同一主机上的多个 Pod 访问远端服务时，服务日志里记录的来源 IP 就相同。[跨机房源地址转换](why-hybridscale.md) 列出了具体规则和转换前后的报文地址。

**Hat** 将运维人员批准的主机清单与 Kubernetes 分配的 Pod 网段合并为拓扑文件。**Boots** 在各台主机上检查路由和 NAT 规则。启用自动修复后，Boots 为获准互通的网段维护免除源地址转换的规则。

## 离线生成拓扑

解压 [Linux amd64 发行包](https://github.com/memeloop-online/hybridscale/releases/latest)，在解压目录中用以下模拟的 Kubernetes 节点清单运行 Hat。普通用户即可离线执行。

```sh
./hybridscale hat --policy examples/policy.json --inventory /dev/stdin <<'JSON'
{"items":[
  {"metadata":{"name":"east"},"spec":{"podCIDR":"10.32.1.0/24"}},
  {"metadata":{"name":"west"},"spec":{"podCIDR":"10.32.2.0/24"}}
]}
JSON
```

在输出的 `nodes` 数组里找到这两条记录：

| 节点 | 策略中指定的 Tailnet IP | Kubernetes 分配的 Pod 网段 |
| --- | --- | --- |
| `east` | `100.64.0.11` | `10.32.1.0/24` |
| `west` | `100.64.0.12` | `10.32.2.0/24` |

如果将清单里的 `west` 改成 `guest`，命令会报错 `NodeList is missing approved nodes`，因为策略要求的 `west` 不在清单中。这条命令只将结果写入标准输出。

## 检查两台实际主机

选两台 Pod 网段不同的 Linux 主机。可信的清单采集机只需用解压出的程序运行 Hat。临时检查时，两台主机也可以直接运行解压出的程序。Boots 需要 `tailscale`、`ip`、`iptables` 命令和读取 NAT 表的权限。

下文假定 `hybridscale` 已加入 `PATH`。如果没有，在解压目录中用 `./hybridscale`，或在[安装主机软件包](packaging.md)后用 `/opt/hybridscale-host/current/hybridscale`。

在采集机上准备 `policy.json`，填入集群 Pod 总网段，以及每台已批准主机的 **Kubernetes 节点名 → Tailnet IPv4 地址**。把下面的值替换为你的实际配置：

```json
{
  "pod_network": "10.32.0.0/16",
  "nodes": {
    "east": "100.64.0.11",
    "west": "100.64.0.12"
  }
}
```

在私有工作目录中，使用有权列出节点的 Kubernetes 身份运行以下命令。Hat 会从节点清单读取各自的 Pod 网段。

```sh
umask 077
kubectl get nodes -o json > nodes.json &&
  hybridscale hat --policy policy.json --inventory nodes.json > topology.new &&
  mv topology.new topology.json
```

成功后，通过经过身份验证的通道把 `topology.json` 单独复制到每台主机。在 `east` 上运行下面两条命令，然后互换两个节点名，在 `west` 上再运行一次：

```sh
hybridscale boots --topology topology.json --node east --plan
hybridscale boots --topology topology.json --node east --diagnose west
```

如果 `findings` 为空且 `transaction: null`，说明受检状态符合计划。否则，先[读懂审计报告](audit.md)，再确定由谁处理。读取失败和规则缺失是两种不同的情况。这两条命令仅做检查，不更改主机，也不发送测试报文。

## 在接收端核对源 IP

在隔离的测试命名空间中，准备两个带 Python 3.8 或更新版本的临时 Pod，允许它们通过 TCP 18080 通信。将下方的名称换成实际值。在第一个终端核实 Pod 所在节点，然后启动一个只接收一次连接的监听程序：

```sh
kubectl -n lab get pod east-test west-test -o wide
kubectl -n lab exec west-test -- python3 -c '
import socket
with socket.create_server(("0.0.0.0", 18080)) as server:
    server.settimeout(60)
    conn, peer = server.accept()
    conn.close()
    print(peer[0])'
```

在一分钟内，从第二个终端发起连接：

```sh
dst=$(kubectl -n lab get pod west-test -o jsonpath='{.status.podIP}')
kubectl -n lab exec east-test -- python3 -c '
import socket, sys
socket.create_connection((sys.argv[1], 18080), timeout=5).close()' "$dst"
```

假如 `east-test` 的 IP 是 `10.32.1.8`，**第一个终端**就应该打印 `10.32.1.8`。互换两个 Pod 的名字再测一次。如果看到的是节点或网桥的地址，在两台主机上分别[诊断路径](diagnosis.md)。通过 Service 访问时，转发和地址转换规则可能不同，需要单独验证。

## 下一步

| 运维任务 | 相关章节 |
| --- | --- |
| 自动更新可信拓扑 | [发布和验证快照](delivery.md) |
| 定时检查主机或升级程序 | [安装 Boots](packaging.md) |
| 让 Boots 独立维护对端规则 | [移交规则管理权](source-preservation.md) |
| 通告子网或查看当前主路由器 | [管理 Pod 路由](route-lifecycle.md) |
| 变更失败后恢复 | [支持与恢复](support.md) |
| 发布通过测试的版本 | [发布流程](releasing.md) |
