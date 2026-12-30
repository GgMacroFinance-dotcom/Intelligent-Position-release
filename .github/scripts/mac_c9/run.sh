#!/usr/bin/env bash
# 仅在空白的 GitHub 托管 macOS arm64 上运行。下载到临时目录，不安装系统服务。
set -euo pipefail
test "$GITHUB_ACTIONS" = true
test "$RUNNER_ENVIRONMENT" = github-hosted
cd "$RUNNER_TEMP/C9"

fetch() {
  curl --retry 2 --connect-timeout 20 --max-time 450 --fail --silent --show-error --location "$1" -o "$2"
  echo "$3  $2" | shasum -a 256 -c -
}
fetch https://github.com/ggml-org/llama.cpp/releases/download/b13797/llama-b13797-bin-macos-arm64.tar.gz engine.tar.gz \
  1aedc922102c8a56ce7db5d12c144f62c01d05450e97b939f232d4ed0fa5bdb2
mkdir llama
tar -xzf engine.tar.gz -C llama
server=$(find "$PWD/llama" -name llama-server -type f -print -quit)
test -x "$server"
fetch https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/a06e946bb6b655725eafa393f4a9745d460374c9/Qwen3-4B-Instruct-2507-Q4_K_M.gguf model.gguf \
  3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597

# 只用本机 CPU。客户端的“本机 Ollama”使用相同的 OpenAI 兼容接口，地址固定在回环。
if lsof -nP -iTCP:11434 -sTCP:LISTEN >/dev/null; then echo "Port in use" >&2; exit 1; fi
"$server" -m "$PWD/model.gguf" --host 127.0.0.1 --port 11434 --alias qwen3-4b-instruct-2507 \
  -ngl 0 -t 3 -tb 3 -np 1 -c 16384 --temp 0 --seed 252 --jinja > model.log 2>&1 &
model_pid=$!
stop() {
  kill "$model_pid" 2>/dev/null || true
  wait "$model_pid" || true
}
trap stop EXIT
for _ in {1..90}; do
  if ! kill -0 "$model_pid" 2>/dev/null; then tail -20 model.log; exit 1; fi
  if curl -fsS http://127.0.0.1:11434/health 2>/dev/null | grep -q ok; then break; fi
  sleep 1
done
curl -fsS http://127.0.0.1:11434/health | grep -q ok
python3 -I -u "$GITHUB_WORKSPACE/.github/scripts/mac_c9/desktop.py"
