# mesh-forward

Windows 组网端口转发管理台。它把本机组网地址上的 TCP 端口转到局域网里的其他机器，并提供需要密码登录的网页，用来添加机器、应用或拆除转发、查看连通状态，以及显示目标机器上的配对命令。

当前转发后端使用 Windows 自带的 `netsh interface portproxy`。管理页默认监听 `8780`。

---

## 中文

### 它做什么

适合这种用法：手机已经通过蒲公英一类组网连到这台 Windows，局域网里的另一台电脑没有加入同一组网。`mesh-forward` 在这台 Windows 的组网地址上开一个端口，把连接转到那台电脑的目标端口。之后可以在目标机器上生成配对，让手机把那台电脑当作与这台 Windows 平级的设备。

网页只显示配对命令，不生成、不保存、不显示配对码。配对码等同于密码，只应留在目标机器上。

### 转发原理

手机能连到局域网里的目标机器，靠的是这台 Windows 在中间传话。目标机器不用安装组网客户端，也不用知道这台 Windows 的组网地址。

去的时候：

1. 手机先连接这台 Windows 的组网入口，例如 `<组网IP>:<监听端口>`。
2. 这台 Windows 收到后，再用自己的局域网地址去连接目标机器，例如 `<目标地址>:<目标端口>`。
3. 目标机器看到的来访者是这台 Windows，不是手机。

回来的时候：

1. 目标机器把回复发给刚才来连接它的这台 Windows。它回的是这台 Windows 的局域网地址，不会去连接 `<组网IP>:<监听端口>`。
2. 这台 Windows 收到回复后，再从原来的组网入口送回给手机。
3. 手机一直以为自己在跟 `<组网IP>:<监听端口>` 通信。

所以：

- 去程：手机 → `<组网IP>:<监听端口>` → `<目标地址>:<目标端口>`
- 回程：目标机器 → 这台 Windows 的局域网地址 → `<组网IP>:<监听端口>` → 手机

`mesh-forward` 负责写入这些 Windows 转发和防火墙规则，并提供管理页。点过「应用」之后，规则由 Windows 保存。管理页可以关掉，转发仍可继续工作。这台 Windows 需要保持开机且未睡眠；组网 IP、目标机器局域网地址或目标端口如果变了，需要重新应用。

配对时，目标机器上的命令要把手机该拨的地址写成 `<组网IP>:<监听端口>`。如果写成目标机器自己的局域网地址，手机在组网外会连不上。

### 环境要求

- Windows
- 已安装并能登录的组网客户端。默认读取网卡名 `OrayBoxVpnEnt` 的 IPv4 地址
- Rust MSVC 工具链，以及 Visual Studio 的 C++ 生成工具
- 应用或拆除转发时，需要用管理员身份运行
- Windows 服务 `IP Helper`（`iphlpsvc`）需要处于运行状态，`portproxy` 才能监听

查看状态不需要管理员权限。非管理员启动时，管理页可以打开，但点「应用」或「拆除转发」会失败。

### 从 GitHub 安装到一台新的 Windows

1. 安装 [Rust](https://rustup.rs/)，并安装 Visual Studio Build Tools，勾选“使用 C++ 的桌面开发”。
2. 克隆仓库并编译：

```powershell
git clone https://github.com/candledragle/mesh-forward.git
cd mesh-forward
cargo build --release
```

3. 用管理员身份打开 PowerShell 或终端，进入仓库目录后启动：

```powershell
.\target\release\mesh-forward.exe
```

也可以指定数据目录：

```powershell
.\target\release\mesh-forward.exe D:\mesh-forward-data
```

不指定时，配置和密码哈希写在当前目录的 `data\`。请在仓库根目录启动，这样 `data\` 会落在已被忽略的本地目录里。

4. 启动成功后，终端会打印本机地址，例如：

```text
local  http://127.0.0.1:8780
mesh   http://<组网IP>:8780
```

如果找不到组网网卡，管理页只会监听 `127.0.0.1`。

### 这台已经在跑管理页的电脑

如果 `mesh-forward` 已经在运行，不必重新克隆。在这台电脑的浏览器打开：

```text
http://127.0.0.1:8780
```

- 还没设密码时，本机打开后会进入设置密码页。
- 已经设过密码时，会进入登录页。
- 手机或其他组网设备要等本机设好密码后，才能打开 `http://<组网IP>:8780`。

当前如果管理页显示“管理员权限：否，应用/拆除会失败”，查看机器状态仍然可用；要应用或拆除转发，先停掉现有进程，再用管理员身份重新启动。

### 第一次设置密码

1. 必须在这台 Windows 本机打开 `http://127.0.0.1:8780`。
2. 设置至少 6 位的管理密码。
3. 之后用这个密码登录。

远程或组网地址不能做首次设密。密码以 Argon2 哈希保存在 `data\auth.toml`，不要把这个文件提交到 Git。

### 添加并应用一台机器

1. 登录管理页。
2. 在添加表单里填写：
   - 名称：便于识别，例如 `office-mac`
   - 目标地址：那台电脑的局域网 IPv4
   - 目标端口：对方实际监听的端口，Orca 桌面端常见为 `6768`
   - 监听端口：本机组网地址上对外提供的端口。第一台通常从 `6769` 起。`6768` 和 `8780` 默认保留
3. 点“添加”。这时只写入配置，还没有建立转发。
4. 确认管理页显示“管理员权限：是”后，在该机器卡片上点“应用”。
5. 核对卡片上的转发规则、端口监听、上游可达、防火墙是否显示“正常”。

“应用”会：

- 添加 `portproxy`：`<组网IP>:<监听端口>` 转到 `<目标地址>:<目标端口>`
- 如该端口还没有可用防火墙规则，则添加名为 `MeshForward <监听端口>` 的入站规则，来源限制为配置里的 `allowed_sources`

如果该监听端口已经有内容不同的转发，程序会拒绝覆盖。

### 拆除和删除

- “拆除转发”：删除该端口的 `portproxy`，以及本工具创建的 `MeshForward <端口>` 防火墙规则。机器条目仍保留。
- “删除”：先尝试拆除转发，再从配置里去掉这台机器。

拆除和删除同样需要管理员身份。

### 在目标机器上配对

转发就绪后，到目标机器本机执行管理页给出的命令，例如：

```text
orca pair --mobile --address <组网IP>:<监听端口>
```

在目标机器上查看并完成配对。不要把配对链接或配对码发到聊天、邮件或 Git 仓库。

手机连上之后，应能在客户端列表里看到这台目标机器。这台做转发的 Windows 需要保持开机且未睡眠，否则该转发端口会暂时不可达。

### 从手机打开管理页

1. 先在 Windows 本机设置管理密码。
2. 手机保持在同一组网中。
3. 打开 `http://<组网IP>:8780`，输入管理密码。

以管理员身份启动时，程序会尝试添加管理页自己的防火墙规则 `MeshForward web 8780`。如果 Private 或 Public 防火墙配置文件是关闭的，页面会提示来源限制这时不会真正生效。

### 配置文件

首次启动若没有 `data\config.toml`，会按默认值自动创建。也可以参考仓库里的 `config.example.toml`。`allowed_sources` 没有内置默认值，应用转发前必须按自己的组网来源填写。

| 字段 | 默认值 | 含义 |
| --- | --- | --- |
| `mesh_interface` | `OrayBoxVpnEnt` | 读取组网 IPv4 的网卡名 |
| `listen_host` | 空 | 空表示使用当前组网 IP |
| `web_port` | `8780` | 管理页端口 |
| `allowed_sources` | 空 | 转发端口和管理页防火墙允许的来源，首次运行需自行填写 |
| `reserved_ports` | `[6768]` | 不允许再分配的监听端口 |
| `firewall_prefix` | `MeshForward` | 本工具创建的防火墙规则名前缀 |

`data\` 含本机真实地址和密码哈希，已被 `.gitignore` 排除。

### 常见问题

- 管理页能开，但应用失败：当前进程不是管理员。退出后用管理员身份重新启动。
- 提示尚未填写 `allowed_sources`：编辑 `data\config.toml`，写入自己的来源网段后再应用。
- 找不到组网 IP：确认组网客户端已连接，且 `mesh_interface` 与实际网卡名一致。
- 规则显示存在，但端口没有监听：确认 `iphlpsvc` 正在运行，再重新应用一次。
- 上游不可达：确认目标机器开机，目标端口正在监听，并且这台 Windows 能访问该局域网地址。
- 手机打不开管理页：先在本机完成设密，并确认手机访问的是组网 IP 和 `8780`。

---

## English

### What it does

`mesh-forward` is a Windows helper for mesh TCP forwarding. It publishes a TCP port on this PC's mesh address and forwards it to another machine on the LAN. A password-protected web UI can add or remove machines, apply or remove forwarding, show connectivity checks, and display the pairing command for the target machine.

The current forwarding backend is Windows `netsh interface portproxy`. The manager listens on port `8780` by default.

The web UI shows the pairing command only. It does not generate, store, or display pairing codes. Treat a pairing code as a password and keep it on the target machine.

### How forwarding works

The phone reaches a LAN machine through this Windows PC. The target machine does not need the mesh client, and it does not need to know this PC's mesh address.

Outbound path:

1. The phone first connects to this PC's mesh entry, for example `<mesh-ip>:<listen-port>`.
2. This PC then uses its own LAN address to connect to the target machine, for example `<target-host>:<target-port>`.
3. The target machine sees this Windows PC as the caller, not the phone.

Return path:

1. The target machine replies to the Windows PC that connected to it. It replies to this PC's LAN address. It does not connect to `<mesh-ip>:<listen-port>`.
2. This PC then sends that reply back to the phone through the original mesh entry.
3. The phone keeps talking to `<mesh-ip>:<listen-port>`.

So:

- Outbound: phone → `<mesh-ip>:<listen-port>` → `<target-host>:<target-port>`
- Return: target machine → this PC's LAN address → `<mesh-ip>:<listen-port>` → phone

`mesh-forward` writes these Windows forwarding and firewall rules and provides the manager UI. After Apply, Windows keeps the rules. The manager can be closed and forwarding can continue. This Windows PC must stay powered on and awake. If the mesh IP, the target LAN address, or the target port changes, apply the route again.

When pairing, the command on the target machine must advertise `<mesh-ip>:<listen-port>` as the address the phone should dial. If it advertises the target machine's own LAN address, the phone cannot reach it from outside that LAN.

### Requirements

- Windows
- A connected mesh client. By default the tool reads the IPv4 address of adapter `OrayBoxVpnEnt`
- The Rust MSVC toolchain and Visual Studio C++ build tools
- Administrator rights to apply or remove forwarding
- The Windows `IP Helper` service (`iphlpsvc`) must be running for `portproxy` to listen

Status checks do not need elevation. If the process is not elevated, the UI still opens, but Apply and Remove fail.

### Install on a new Windows PC

1. Install [Rust](https://rustup.rs/) and Visual Studio Build Tools with the Desktop development with C++ workload.
2. Clone and build:

```powershell
git clone https://github.com/candledragle/mesh-forward.git
cd mesh-forward
cargo build --release
```

3. Start it from an elevated terminal in the repository root:

```powershell
.\target\release\mesh-forward.exe
```

You can pass a data directory:

```powershell
.\target\release\mesh-forward.exe D:\mesh-forward-data
```

If omitted, config and the password hash are stored in `.\data`. Start from the repository root so `data\` stays in the ignored local directory.

4. On success the process prints:

```text
local  http://127.0.0.1:8780
mesh   http://<mesh-ip>:8780
```

If the mesh adapter is missing, the manager listens on `127.0.0.1` only.

### If the manager is already running

Open this address on the Windows PC itself:

```text
http://127.0.0.1:8780
```

- If no password is set yet, the local page opens the setup form.
- If a password is already set, the page opens the login form.
- Phones and other mesh peers can open `http://<mesh-ip>:8780` only after the password has been set on the PC.

If the page says administrator rights are missing, status checks still work. Stop the process and start it again as Administrator before applying or removing forwarding.

### Set the password

1. Open `http://127.0.0.1:8780` on the Windows PC itself.
2. Set a password of at least 6 characters.
3. Log in with that password.

First-time setup is allowed only from loopback. The password is stored as an Argon2 hash in `data\auth.toml`. Do not commit that file.

### Add and apply a machine

1. Log in.
2. Fill in the add form:
   - Name: a label such as `office-mac`
   - Target address: the LAN IPv4 of the other computer
   - Target port: the port that computer is listening on; Orca desktop commonly uses `6768`
   - Listen port: the port published on this PC's mesh address. The first extra machine usually starts at `6769`. `6768` and `8780` are reserved by default
3. Click Add. This only saves config.
4. Confirm the page shows administrator rights as yes, then click Apply on that machine card.
5. Check that the Rule, Listen, Upstream, and Firewall badges show OK.

Apply will:

- Create a `portproxy` from `<mesh-ip>:<listen-port>` to `<target-host>:<target-port>`
- Add an inbound firewall rule named `MeshForward <listen-port>` if that port does not already have an enabled rule, limited to `allowed_sources`

If the listen port already has a different forward, the tool refuses to overwrite it.

### Remove and delete

- Remove deletes the `portproxy` for that port and the `MeshForward <port>` firewall rule created by this tool. The machine entry stays in the list.
- Delete tries to remove forwarding first, then deletes the machine from config.

Both actions need Administrator rights.

### Pair on the target machine

After forwarding is ready, run the command shown in the UI on the target machine itself, for example:

```text
orca pair --mobile --address <mesh-ip>:<listen-port>
```

Complete pairing on that machine. Do not paste pairing links or codes into chat, email, or the Git repository.

The Windows PC that performs forwarding must stay powered on and awake, or the forwarded port becomes unreachable.

### Open the manager from a phone

1. Set the password on the Windows PC first.
2. Keep the phone on the same mesh.
3. Open `http://<mesh-ip>:8780` and log in.

When started as Administrator, the tool tries to add its own manager firewall rule, `MeshForward web 8780`. If the Private or Public firewall profiles are off, the UI warns that source restrictions are not actually enforced.

### Configuration

If `data\config.toml` is missing, the first start writes the defaults. See `config.example.toml` for a commented sample. `allowed_sources` has no built-in default and must be set to your own mesh source range before applying forwarding.

| Field | Default | Meaning |
| --- | --- | --- |
| `mesh_interface` | `OrayBoxVpnEnt` | Adapter name used to read the mesh IPv4 address |
| `listen_host` | empty | Empty means use the current mesh IP |
| `web_port` | `8780` | Manager port |
| `allowed_sources` | empty | Allowed sources for forwarding and manager firewall rules; set this on first run |
| `reserved_ports` | `[6768]` | Listen ports that must not be assigned |
| `firewall_prefix` | `MeshForward` | Prefix for firewall rules created by this tool |

`data\` contains local addresses and the password hash, and is excluded by `.gitignore`.

### Troubleshooting

- The UI opens but Apply fails: the process is not elevated. Restart it as Administrator.
- The UI says `allowed_sources` is empty: edit `data\config.toml`, set your own source range, then apply again.
- Mesh IP is missing: confirm the mesh client is connected and `mesh_interface` matches the adapter name.
- The rule exists but the port is not listening: confirm `iphlpsvc` is running, then apply again.
- Upstream is unreachable: confirm the target machine is on, the target port is listening, and this PC can reach that LAN address.
- The phone cannot open the manager: set the password locally first, then use the mesh IP and port `8780`.

## License

MIT
