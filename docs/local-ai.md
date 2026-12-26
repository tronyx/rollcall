# 🤖 Running your own AI model

**Read a label** in **Add spool** reads the text on a spool's label or box without any AI model. An AI model fills in what that text leaves out, and reads the photos itself when the text isn't enough, which takes a model that can look at pictures. You can use Claude with an API key, or run a free model on your own computer with [Ollama](https://ollama.com/), so the photos never leave your network. This page sets up Ollama on Windows or on Linux with Docker, and connects Rollcall to it. No graphics card at home? A [hosted GPU on RunPod](#-a-hosted-gpu-runpod) works too, billed by the second.

The same model also fills the gaps when you paste a link to a product page (see [Link parser](link-parser.md)).

## 🎯 Which model to run

The model has to take pictures (a "vision" model), and it has to fit in your graphics card's memory. These work well for labels:

| Graphics card memory | Model | Download | Notes |
| --- | --- | --- | --- |
| 16 GB or more | `gemma3:12b` | about 8 GB | The one we recommend. Reads small print and lot numbers well. |
| 8 to 12 GB | `qwen2.5vl:7b` | about 6 GB | Good at text in photos. |
| 6 GB, or no graphics card | `gemma3:4b` | about 3 GB | Works on a processor alone, but a label takes a minute or more. |

Two settings matter more than the model:

- **Context length 16384.** A photo takes thousands of tokens. With Ollama's smaller default, the model runs out of room before it finishes its answer, and Rollcall says **The model didn't answer: the local model's answer was cut off**.
- **Not a "thinking" model.** Models that reason before answering (such as `qwen3` or `deepseek-r1`) spend the context on thinking and get cut off the same way. The models in the table answer straight away.

Rollcall waits up to 5 minutes for an answer. A label usually takes 10 to 30 seconds on a graphics card, plus a few seconds the first time while the model loads.

## 🪟 Windows

### Install Ollama

1. Download **OllamaSetup.exe** from [ollama.com/download](https://ollama.com/download/windows) and run it. It installs for your account only, without asking for admin rights, and starts Ollama in the notification area (the llama icon by the clock).
2. Keep your graphics driver up to date (NVIDIA, or AMD Radeon).

### Let Rollcall reach it, with a long enough context

Out of the box Ollama only answers programs on the same computer, and uses a short context. Set two environment variables:

1. Right-click the llama icon by the clock and pick **Quit Ollama**.
2. Open **Start**, type `environment`, and pick **Edit environment variables for your account**.
3. Under **User variables** (or **System variables**, for every account on the PC, which needs admin rights), click **New…** and add each of these:

    | Variable name | Variable value | What it does |
    | --- | --- | --- |
    | `OLLAMA_HOST` | `0.0.0.0:11434` | Answers other computers on your network, such as the server Rollcall runs on. |
    | `OLLAMA_CONTEXT_LENGTH` | `16384` | Room for a photo and the answer. |
    | `OLLAMA_KEEP_ALIVE` | `24h` | Optional: keeps the model loaded, so a label doesn't wait for it to load. Use `-1` to keep it loaded until Ollama stops. |

4. Click **OK**, then start **Ollama** again from the Start menu.

    ![The three Ollama variables in Windows' Environment Variables window](images/ollama-windows-env.png)

Recent versions of the Ollama app also have these in its own **Settings** window (**Expose Ollama to the network** and **Context length**); either way works.

### Open the firewall to Rollcall's server only

Ollama has no password, so let only the server that runs Rollcall in. In **PowerShell as administrator**, with your Rollcall server's address in place of `192.168.1.10`:

```powershell
New-NetFirewallRule -DisplayName "Ollama for Rollcall" -Direction Inbound `
  -Protocol TCP -LocalPort 11434 -RemoteAddress 192.168.1.10 -Action Allow
```

### Download the model

In PowerShell (not as administrator):

```powershell
ollama pull gemma3:12b
ollama run gemma3:12b "Say hello"
ollama ps
```

`ollama ps` should show the model with **100% GPU** and a **CONTEXT** of **16384**. If it says a mix such as `25%/75% CPU/GPU`, the model doesn't fit in the graphics card: pick a smaller one from the table, or close games and other programs that use the card.

![PowerShell: ollama ps shows gemma3:12b loaded, 100% GPU, context 16384](images/ollama-ps.png)

Your computer's address on the network is in `ipconfig` under **IPv4 Address**, such as `192.168.1.50`. Give it a fixed address (a DHCP reservation in your router), so Rollcall can always find it.

Out of the box, Ollama starts when you sign in to Windows, so the computer has to be on and signed in for the model to help **Read a label**. To have it ready as soon as the PC starts, signed in or not, run it from Task Scheduler instead (next).

### Start it with Windows, without signing in

Two scheduled tasks do it: **Ollama Server** runs Ollama when the PC starts, and **Ollama Preload Model** loads the model into the graphics card and keeps it there, so the first label doesn't wait for it. Both run as the SYSTEM account, whether anyone is signed in or not.

Before you start:

- **Use System variables.** The SYSTEM account doesn't see your own account's variables, so `OLLAMA_HOST`, `OLLAMA_CONTEXT_LENGTH` and `OLLAMA_KEEP_ALIVE` go under **System variables** in the Environment Variables window. Add `OLLAMA_MODELS` there too, set to the models folder you already downloaded into, such as `C:\Users\<you>\.ollama\models`. Otherwise SYSTEM looks in its own profile, finds no models, and the preload fails with "model not found".
- **Stop the app from starting its own copy.** Quit Ollama from the tray, then turn **Ollama** off in **Settings › Apps › Startup**, so the tray app doesn't start a second server on the same port when you sign in.

Save the preload script as `C:\ProgramData\Ollama\preload.ps1` (a folder every account can read), with your model's name in it:

```powershell
# Wait until the Ollama API is listening
while (-not (Test-NetConnection -ComputerName 127.0.0.1 -Port 11434 -InformationLevel Quiet)) {
    Start-Sleep -Seconds 2
}

# Preload gemma3:12b into GPU memory and keep it loaded indefinitely
$body = '{"model": "gemma3:12b", "keep_alive": -1}'
Invoke-RestMethod -Uri "http://127.0.0.1:11434/api/generate" -Method Post -Body $body -ContentType "application/json"
```

Then make both tasks. In **PowerShell as administrator**, signed in as the account that installed Ollama (so the path to `ollama.exe` is right):

```powershell
$ollama    = "$env:LOCALAPPDATA\Programs\Ollama\ollama.exe"
$startup   = New-ScheduledTaskTrigger -AtStartup
$system    = New-ScheduledTaskPrincipal -UserId "SYSTEM" -LogonType ServiceAccount -RunLevel Highest
# No time limit: Task Scheduler stops a task after 3 days by default.
$settings  = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) `
               -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries

Register-ScheduledTask -TaskName "Ollama Server" -Trigger $startup -Principal $system -Settings $settings `
  -Action (New-ScheduledTaskAction -Execute $ollama -Argument "serve")

Register-ScheduledTask -TaskName "Ollama Preload Model" -Trigger $startup -Principal $system -Settings $settings `
  -Action (New-ScheduledTaskAction -Execute "powershell.exe" `
    -Argument '-NoProfile -ExecutionPolicy Bypass -File "C:\ProgramData\Ollama\preload.ps1"')
```

Or make them by hand in **Task Scheduler › Create Task…**, once for each:

| Tab | Ollama Server | Ollama Preload Model |
| --- | --- | --- |
| **General** | **Change User or Group…** › `SYSTEM`; tick **Run with highest privileges** | The same |
| **Triggers** | **New…** › **At startup** | The same |
| **Actions** | **Start a program**: the `ollama.exe` path above, arguments `serve` | **Start a program**: `powershell.exe`, arguments `-NoProfile -ExecutionPolicy Bypass -File "C:\ProgramData\Ollama\preload.ps1"` |
| **Settings** | Untick **Stop the task if it runs longer than** | The same |

![Ollama Server's General tab: runs as SYSTEM, whether signed in or not, with highest privileges](images/ollama-task-general.png)

![Ollama Server's action: start ollama.exe with the argument serve](images/ollama-task-actions.png)

To start them now without restarting, right-click each task and pick **Run**, Ollama Server first. A minute later `ollama ps` shows the model with **Forever** under **UNTIL**.

When you change a variable or the model later, right-click **Ollama Server** › **End**, then **Run** both tasks again. Update Ollama by running the new installer; it may put Ollama back in the Startup apps, so turn it off there again.

## 🐧 Linux with Docker

You need Docker, and for a graphics card its container support:

- **NVIDIA**: the NVIDIA driver and the [NVIDIA Container Toolkit](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/install-guide.html). Check it with `docker run --rm --gpus all ubuntu nvidia-smi`, which should list your card.
- **AMD**: the ROCm driver, and the `ollama/ollama:rocm` image instead (below).

### On its own computer

Save this as `compose.yaml` in a folder of its own, such as `~/ollama`:

```yaml
services:
  ollama:
    image: ollama/ollama
    container_name: ollama
    restart: unless-stopped
    ports:
      - "11434:11434"
    environment:
      OLLAMA_CONTEXT_LENGTH: "16384"
      OLLAMA_KEEP_ALIVE: "24h"
    volumes:
      - ollama:/root/.ollama
    deploy:
      resources:
        reservations:
          devices:
            - driver: nvidia
              count: all
              capabilities: [gpu]

volumes:
  ollama:
```

For an AMD card, use `image: ollama/ollama:rocm`, and in place of the `deploy:` section:

```yaml
    devices:
      - /dev/kfd
      - /dev/dri
```

For no graphics card, leave the `deploy:` section out.

Then start it and download the model:

```bash
docker compose up -d
docker compose exec ollama ollama pull gemma3:12b
docker compose exec ollama ollama run gemma3:12b "Say hello"
docker compose exec ollama ollama ps
```

As on Windows, `ollama ps` should show **100% GPU** and a context of **16384**.

The port is open to your whole network. To let only Rollcall's server in, use your firewall, for example with `ufw`:

```bash
sudo ufw allow from 192.168.1.10 to any port 11434 proto tcp
```

Docker writes its own firewall rules for published ports, and they skip `ufw`. If that matters on your network, publish the port on one address only, such as `"192.168.1.50:11434:11434"`, or run Ollama on the same server as Rollcall (next).

### On the same server as Rollcall

Add the `ollama` service above to Rollcall's own `compose.yaml` (and `ollama:` under its `volumes:`), and leave out `ports:`. Rollcall then reaches it by its service name, `http://ollama:11434`, and nothing else on your network can.

## ⛅ A hosted GPU: RunPod

No graphics card to spare? [RunPod](https://www.runpod.io/) rents one by the second, and its **Serverless vLLM** endpoints answer the same OpenAI-compatible API that Ollama does. Your photos go to RunPod instead of staying on your network.

1. In RunPod, open **Serverless**, create a **vLLM** endpoint, and give it a vision model from Hugging Face, such as `Qwen/Qwen2.5-VL-7B-Instruct`. A GPU with 24 GB is plenty for a 7B model. Set **Max model length** to `16384`, for the same reason as Ollama's context length [above](#-which-model-to-run).
2. Copy the endpoint's **ID** from its page, and make an **API key** under **Settings › API Keys**.
3. In Rollcall's **Settings › AI**, pick **OpenAI-compatible (local or hosted)**:
    - **Server address**: `https://api.runpod.ai/v2/ENDPOINT_ID/openai/v1`, with your endpoint's ID in place of `ENDPOINT_ID`.
    - **Model**: the Hugging Face name you deployed, exactly, such as `Qwen/Qwen2.5-VL-7B-Instruct` (or the name you set in `OPENAI_SERVED_MODEL_NAME_OVERRIDE`).
    - **API key**: your RunPod API key.
4. **Save**, then **Test**.

With **Active workers** at 0 (the cheapest), RunPod starts a worker when a request comes in and stops it after a few seconds of quiet. The first label after a while then waits for the worker to start and load the model, often a minute or more; Rollcall waits up to 5 minutes, so a slow first **Test** is normal. One active worker answers at once but is billed all the time.

## 🔧 Connect Rollcall

1. In Rollcall, open **Settings › AI** (admins only) and pick **OpenAI-compatible (local or hosted)**.
2. **Server address**: Ollama's address as Rollcall's server sees it, such as `http://192.168.1.50:11434`, or `http://ollama:11434` when both run in the same Compose file. Leave the API key empty.
3. **Model**: the name you pulled, such as `gemma3:12b`.
4. **Save**, then **Test**. It reads a short sample and says **It works** with what it read.

![Settings › AI with OpenAI-compatible (local or hosted) picked, the address of the Windows PC running Ollama and gemma3:12b, saved and ready to Test](images/ai-local-model.png)

Now **Read a label** in **Add spool** has the model to fall back on: take a photo of the label or box (up to 3 photos), and Rollcall offers the matching catalog filaments, or fills in a new one from the label, for you to check before saving. See [reading a label](spools.md#-reading-a-label).

![On a phone: Read a label found the filament in the Open Filament Database and filled in the form with the lot number from the label](images/read-a-label-result.png)

The request goes from Rollcall's server to Ollama, not from your browser. So it works the same from your phone, or from outside your home through a [reverse proxy](reverse-proxy.md), and Ollama never needs to be reachable from the internet. Don't forward port 11434 on your router.

[A hosted Rollcall](configuration.md#-a-hosted-rollcall) is the exception: its server isn't on your network, so it takes only a model server at an internet address, such as the [RunPod](#-a-hosted-gpu-runpod) one.

## 🩺 When it doesn't work

| What Rollcall says | What to do |
| --- | --- |
| **the local model's answer was cut off** | The context is too short. Set `OLLAMA_CONTEXT_LENGTH` to `16384`, restart Ollama, and check `ollama ps`. Use a model that doesn't "think". |
| **calling the local model** (connection refused or timed out) | Rollcall's server can't reach Ollama. Check `OLLAMA_HOST` is `0.0.0.0:11434` on Windows, the firewall rule names the right server address, and the computer is on. From the Rollcall server, `curl http://192.168.1.50:11434/api/version` should answer. |
| **the local model returned 404 … not found** | The model name doesn't match. `ollama list` shows the exact names; copy one, tag included. |
| An error about images, or an answer with nothing from the label | The model can't take pictures. Use one from the table above. |
| `ollama ps` shows a **CONTEXT** of 4096 although `OLLAMA_CONTEXT_LENGTH` is 16384 | Something else picked the context. The Ollama app's own **Settings › Context length** wins over the variable on recent versions: set it to 16k there too. A script or task that loads the model through the API with its own `num_ctx` sets it as well. Then quit Ollama from the tray, start it again, and check `ollama ps` once Rollcall has read a label. |
| It works but takes minutes | The model runs (partly) on the processor. `ollama ps` shows how much is on the graphics card; pick a smaller model if it isn't 100% GPU. |
| The first label after a while is slow | The model was unloaded. Set `OLLAMA_KEEP_ALIVE` (above). |

For anything else, Rollcall's log has the full message: `docker compose logs rollcall` (see [Troubleshooting](troubleshooting.md)).
