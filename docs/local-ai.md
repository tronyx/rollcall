# 🤖 Running your own AI model

**Read a label** in **Add spool** reads a photo of a spool's label or box with an AI model that can look at pictures. You can use Claude with an API key, or run a free model on your own computer with [Ollama](https://ollama.com/), so the photos never leave your network. This page sets up Ollama on Windows or on Linux with Docker, and connects Rollcall to it.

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

Ollama starts when you sign in to Windows. The computer has to be on and signed in for **Read a label** to work.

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

## ⚙️ Connect Rollcall

1. In Rollcall, open **Settings › AI** (admins only) and pick **A model on your own server**.
2. **Server address**: Ollama's address as Rollcall's server sees it, such as `http://192.168.1.50:11434`, or `http://ollama:11434` when both run in the same Compose file. Leave the API key empty.
3. **Model**: the name you pulled, such as `gemma3:12b`.
4. **Save**, then **Test**. It reads a short sample and says **It works** with what it read.

![Settings › AI with A model on your own server picked, the address of the Windows PC running Ollama, gemma3:12b, and Test saying It works](images/ai-local-model.png)

Now **Add spool** has **Read a label**: take a photo of the label or box (up to 3 photos), and Rollcall offers the matching catalog filaments, or fills in a new one from the label, for you to check before saving. See [reading a label](spools.md#-reading-a-label).

![On a phone: Read a label found the filament in the Open Filament Database and filled in the form with the lot number from the label](images/read-a-label-result.png)

The request goes from Rollcall's server to Ollama, not from your browser. So it works the same from your phone, or from outside your home through a [reverse proxy](reverse-proxy.md), and Ollama never needs to be reachable from the internet. Don't forward port 11434 on your router.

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

For anything else, Rollcall's log has the full message: `docker logs rollcall` (see [Troubleshooting](troubleshooting.md)).
