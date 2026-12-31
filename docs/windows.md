# 🪟 Rollcall on Windows

[← All documentation](README.md)

Rollcall for Windows runs on your PC, without Docker or a server. It starts with the PC and keeps running while nobody is signed in to Windows, and you can use it from your phone at home.

**It runs only while the PC is on and awake.** While the PC sleeps, your phone can't open Rollcall, and Rollcall doesn't notice prints. If you want it to always be there, set the PC not to sleep in Windows' power settings, or run Rollcall [in Docker](installation.md) on a computer that stays on.

## 📋 What you need

- 64-bit Windows 10 or 11, on an Intel or AMD processor.
- An administrator on that PC, for the installer.

## 📥 Installing it

**The installer isn't signed, so Windows warns you when you open it.** A signature costs money every year, and Rollcall doesn't have one. You can [check the download](#-checking-the-download) yourself first.

1. Download [RollcallSetup-x86_64.exe](https://github.com/tronyx/rollcall/releases/latest/download/RollcallSetup-x86_64.exe) and open it.
2. When Windows says "Windows protected your PC", choose **More info**, then **Run anyway**. Windows then asks for an administrator, and says "Unknown publisher".
3. Leave **Let phones and other devices on my home network open Rollcall** ticked if you want to use it from your phone. You can turn it on later too.
4. Choose **Next**, then **Install**.
5. The last page shows a setup code. Choose **Copy**, leave **Open Rollcall** ticked, and choose **Finish**.
6. Rollcall opens in your browser. Create the first account, which is the admin, with the setup code.

On some PCs, Smart App Control blocks apps that aren't signed, with no way to allow a single one. Use Docker on those, or another computer.

Rollcall uses port 8080. If another program has it, the installer takes the next free one, up to 8099.

## 📌 The icon

The Rollcall icon is near the clock, where Windows may hide it behind the **^** arrow. Click it to open Rollcall. Right-click it for its menu:

| In the menu | What it does |
| --- | --- |
| **Open Rollcall** | Opens it in your browser |
| **Use on your phone** | Shows the address and a QR code for your phone, and helps when something blocks it |
| **Show the setup code** | Shows the code for the first account. It's there only until that account exists |
| **Stop Rollcall**, **Start Rollcall**, **Restart Rollcall** | What they say. Windows asks for an administrator |
| **Get the latest version** | Opens this guide |
| **Quit icon** | Closes the icon only. Rollcall keeps running |

The icon starts when you sign in. To stop that, turn off **Rollcall** in Task Manager under **Startup apps**. If you closed it, open **Rollcall** from the Start menu.

## 📱 On your phone

1. Connect the phone to the same network as the PC.
2. Right-click the Rollcall icon and choose **Use on your phone**. An admin also finds that page under **Settings › Use on your phone**.
3. Point the phone's camera at the QR code.

If only the PC can open Rollcall, the icon offers to change that. If Windows has your network marked as public, it blocks the phone. The icon says so and opens the Windows page where you choose **Private network**. Do that only for your home network.

Rollcall is on plain `http://` here. Two things on a phone need HTTPS and don't work: scanning barcodes with the camera, and writing NFC tags. For those, put Rollcall behind a [reverse proxy](reverse-proxy.md) with HTTPS.

Windows' firewall lets in only devices on the same private network. Don't open the port to the internet on your router: over plain `http://`, others could read your password.

To let only this PC open Rollcall again, open Terminal as an administrator and run:

```powershell
& "$env:ProgramFiles\Rollcall\rollcall-cli.cmd" service phone off
```

## 🖨️ Printers

Rollcall connects to printers on your home network [directly](printers.md). You don't need the [Rollcall Connector](connector.md), which is for a Rollcall on another network.

## 🔄 Updating

Rollcall says so when a newer version is out, but doesn't update itself. Download the new [RollcallSetup-x86_64.exe](https://github.com/tronyx/rollcall/releases/latest/download/RollcallSetup-x86_64.exe) and open it. It makes a backup, replaces the old version and starts Rollcall again. Your data, your settings and whether phones can open Rollcall stay as they are.

If the backup fails, the installer says why and asks whether to update without one. Choose **No** and solve the problem first if you can. You can't install an older version over a newer one.

## 💾 Backups

**Settings › Backups** makes backups and restores them, on a schedule if you like. They are saved on the same PC, so [keep a copy somewhere else](docker.md#-a-copy-somewhere-else) too. To move to another PC, restore a backup there.

Rollcall encrypts the passwords and tokens it saves for other services. The key is the file `secret.key` in the data folder. Keep a copy of it apart from your backups: restoring those passwords on another PC needs it.

## 🗂️ Where it keeps things

| | |
| --- | --- |
| Program | `C:\Program Files\Rollcall` |
| Data: database, photos, backups and `secret.key` | `C:\ProgramData\Rollcall` |
| Settings | `C:\ProgramData\Rollcall\rollcall.env` |
| Logs | `C:\ProgramData\Rollcall\logs` |

Only Rollcall and administrators can open the data folder. `ProgramData` is a hidden folder: type its address in File Explorer.

The settings file holds the settings under [Configuration](configuration.md), one `NAME=value` on a line. Put a value with spaces or special characters in double quotes, and write folders with `/`. Edit the file as an administrator, then choose **Restart Rollcall** in the icon's menu.

Rollcall is a Windows service with an account of its own, `NT SERVICE\Rollcall`, which has fewer rights than you do. To let it use a folder of yours, such as a [model library](models.md#-model-library), give that account permission to read it.

## 🔐 A forgotten password

Another admin can reset it under **Settings › Accounts**. If there is no one else, open Terminal as an administrator and run this, with your user name in place of `USERNAME`:

```powershell
& "$env:ProgramFiles\Rollcall\rollcall-cli.cmd" reset-password USERNAME
```

It shows a new password. Change it once you're signed in.

## 🩺 When something doesn't work

- **The icon says "Rollcall is stopped"**: choose **Start Rollcall**. If it doesn't start, the message says why. The newest file in the logs folder has more.
- **The installer says that another user made the folder**: something made `C:\ProgramData\Rollcall` before Rollcall did. Rollcall doesn't trust it, since that user could read or change your data. Look at what is in it, delete it as an administrator, and run the installer again.
- **The phone can't open it**: check that the PC is awake and that both are on the same network, not a guest network. Then choose **Use on your phone** in the icon's menu. A security program with its own firewall may need to allow Rollcall too.
- **The address changed**: routers can give the PC a new address. Look it up again with **Use on your phone**, or have your router always give the PC the same one.

For anything else, see [Troubleshooting](troubleshooting.md).

## 🗑️ Uninstalling

Uninstall **Rollcall** in Windows' **Settings › Apps**. It asks whether to delete your data too, and keeps it unless you choose **Yes**. If you keep it, installing Rollcall again brings everything back.

## 🔏 Checking the download

Each release has the SHA-256 checksum of the file in [SHA256SUMS](https://github.com/tronyx/rollcall/releases/latest/download/SHA256SUMS). In PowerShell, in the folder you downloaded it to, this shows the file's own, which should be the same:

```powershell
Get-FileHash RollcallSetup-x86_64.exe
```

GitHub also keeps a public record that the file came from Rollcall's own build. With the [GitHub CLI](https://cli.github.com/):

```powershell
gh attestation verify RollcallSetup-x86_64.exe --repo tronyx/rollcall
```

Neither one stops the warning.
