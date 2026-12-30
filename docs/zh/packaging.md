# Hybridscale 主机软件包

主机每次只运行一个离线 `boots` 检查。安装程序不会启动服务、改变网络、下载发布包或编辑 GitOps 模板。每台主机只用 systemd 或 OpenRC 其中之一调度 Boots。以下命令以 root 身份在目标主机上执行，从审核过的源码树或经过验证并解压的发布包目录开始。两者都包含 `packaging/`、`docs/` 和 `README.md`。请保留原始压缩包和校验文件，安装时还要用到。

## 安装与接入

Linux amd64 发布包只含一个静态链接的 musl 二进制，在 glibc 和 musl 主机上都能运行。Alpine 不需要 glibc 兼容层。

安装程序需要 POSIX `sh`、支持 gzip 的 `tar`、`sha256sum`、`cmp`、`install`、`mktemp`、`readlink` 和 `mv -T`。OpenRC 还需要 `timeout`。[v1.0.1 的 Alpine 实机测试](support.md)使用 `iproute2-minimal` 提供支持 JSON 的 `ip`。BusyBox 里的 `ip` 不够用。

```sh
apk add coreutils iproute2-minimal
command -v ip
ip -j -4 route show table all
```

最后一条命令应返回 JSON 数组。如果看到用法提示或不识别 `-j` 的错误，先检查服务通过 `PATH` 找到的是哪个 `ip`，再运行 Boots。不要公开路由输出。Boots 还会使用 `tailscale` 和 IPv4 `iptables`。启用 apply 时，每台主机的 `iptables-restore` 和 `iptables` 必须使用同一后端（`nft` 或 `legacy`）。安装期间不要切换主机已选的后端。

把 [v1.0.1](https://github.com/memeloop-online/hybridscale/releases/tag/v1.0.1) 的 `hybridscale-v1.0.1-linux-amd64.tar.gz` 和配套的 `.tar.gz.sha256` 文件放到 `/srv/releases`。安装程序会复制压缩包，计算校验和并与发布的校验行逐字比较，通过后才解出 `hybridscale`。这能发现文件损坏，但无法发现两个文件同时被替换。请独立验证校验文件的来源。

下面的命令**仅用于全新安装**。把 `east` 换成已批准的节点名，按需选择 `systemd`（默认）或 `openrc`。已安装软件包的主机请走下方的升级流程。重新安装时可能仍有上次卸载后保留的配置，请先检查，不要重置。

```sh
(
  set -eC
  INIT=systemd sh packaging/install.sh install v1.0.1 /srv/releases
  /opt/hybridscale-host/current/hybridscale --version
  readlink /opt/hybridscale-host/current

  cd /etc/hybridscale
  umask 077
  for file in host-node host-mode owns-k3s-pod-peer; do
    if [ -e "$file" ] || [ -L "$file" ]; then
      echo "Review existing /etc/hybridscale/$file" >&2
      exit 1
    fi
  done
  printf '%s\n' east >host-node
  printf '%s\n' audit >host-mode
)
```

预期依次输出 `hybridscale 1.0.1` 和 `releases/v1.0.1`。这只确认当前选中的二进制，不代表主机已接入。在 `west` 上，把 `west` 写入 `host-node`，同步时使用 `--node west`。不要复制 `east` 的写入权标记。

`/etc/hybridscale` 和所有控制文件都应归 root 所有，其他用户不可写。按照[签名拓扑分发](delivery.md)的步骤固定 `public.pem`，用 `/opt/hybridscale-host/current/hybridscale` 执行一次 `sync`。切勿安装签名私钥。另行安排定期刷新。即使重启或发布端不可用，服务也只从上次安装的 `/etc/hybridscale/verified.json` 读取拓扑。它仍需观测本机的 Tailscale 和内核状态。

安排调度前，手动运行 `/opt/hybridscale-host/run`。缺少 `host-mode` 时默认为审计。检查[审计输出](audit.md)：发现配置偏差时退出码为 2，观测不完整时为 3。非零退出码会表现为服务检查失败。

## 安排调度和交接写入权

* **systemd：** 先运行 `systemctl daemon-reload`，再运行 `systemctl enable --now hybridscale-host.timer`。检查在开机两分钟后运行，之后每次完成五分钟后再次运行。用 `journalctl -u hybridscale-host.service` 查看日志。
* **OpenRC：** `rc-service hybridscale-host start` 执行一次检查。用 `rc-update add hybridscale-host default` 设置开机运行。之后可手动或通过自行管理的调度程序调用 `rc-service hybridscale-host restart` 再次检查。停止服务不会撤销规则。

要启用自动修复，先用 `verified.json` [预览带标签的规则](source-preservation.md)。若试点使用定时器，**保持同步运行**，并保留防止旧 NAT 写入程序重新接管的保护标记。只停用原写入者的定时器，等待其服务结束。也要暂停本软件包的调度。记录写入权前确认没有写入者正在运行；软件包的标记不能替代原保护机制。

用接入时记录的节点名创建新标记。`set -C` 防止覆盖已有标记，只有切换模式时才用 `>|` 明确允许覆盖。若运行失败，保持调度暂停，先检查标记和模式再重试。

```sh
(
  set -eC
  cd /etc/hybridscale
  umask 077
  node=$(cat host-node)
  test -n "$node"
  printf '%s\n' "$node" >owns-k3s-pod-peer
  printf '%s\n' apply >|host-mode
  /opt/hybridscale-host/run
)
```

启用软件包调度前，双向新建连接，分别在接收端核对 Pod 源地址。若要交还写入权，停用该调度，等软件包服务结束，把 `audit` 写入 `host-mode`，并且**只删除** `owns-k3s-pod-peer`。保持同步和原保护机制不变，恢复试点写入者的定时器并验证流量。不要清理现有规则。

## 升级、回退和卸载

一次只执行一项操作。暂停主机调度，等正在运行的检查结束，保持同步运行。切换前先设为审计模式。下面用之前准备的压缩包将已有的 **v0.6.0** 升级到 **v1.0.1**。请从解压后的 v1.0.1 目录运行。若要回退，把升级命令换成 `sh packaging/install.sh revert`。

```sh
printf '%s\n' audit >/etc/hybridscale/host-mode
sh packaging/install.sh upgrade v1.0.1 /srv/releases
bin=/opt/hybridscale-host/current/hybridscale
"$bin" --version
"$bin" boots --node "$(cat /etc/hybridscale/host-node)" \
  --topology /etc/hybridscale/verified.json
```

在 `/opt/hybridscale-host` 下，`current` 指向 `releases/vX.Y.Z`。升级时先将旧目标保存为 `previous`，再切换 `current`。回退时先校验备用二进制，再依次修改 `current` 和 `previous`。两次重命名不构成一个事务；操作中断后，先检查两个链接和保留的版本，再重试。恢复 apply 模式前先审核上面的直接审计结果。重新确认写入权和流量后再恢复调度。

卸载前先交还写入权。使用 systemd 时，运行 `systemctl disable --now hybridscale-host.timer`，等服务结束。使用 OpenRC 时，移除周期调度和开机项（`rc-update del hybridscale-host default`），等检查结束，再运行 `rc-service hybridscale-host stop`，**然后才能删除脚本**。执行 `sh packaging/install.sh uninstall`，使用 systemd 时再执行 `systemctl daemon-reload`。文件被修改或软件包目录出现意外条目会阻止卸载；先检查并保留本地修改，再还原已安装的文件并重试。配置、密钥、已验签的本地存储和生效中的规则都会保留。

## 无特权安装测试

每种初始化系统使用一个全新的绝对路径作为 `DESTDIR`，所有操作都要导出该变量。例如先执行 `DESTDIR=$(mktemp -d); export DESTDIR`，再运行 `INIT=openrc sh packaging/install.sh install v1.0.1 /path/to/fixtures`。检查 `"$DESTDIR/opt/hybridscale-host/current"`，在 `"$DESTDIR/etc/hybridscale"` 下准备配置。测试参数时，用能记录参数的模拟二进制。`DESTDIR` 只重定向文件，**不隔离**内核网络访问；切勿在这种测试中执行真正的 apply。
