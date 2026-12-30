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
fetch https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf model.gguf \
  00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4

# 只用本机 CPU。客户端的“本机 Ollama”使用相同的 OpenAI 兼容接口，地址固定在回环。
if lsof -nP -iTCP:11434 -sTCP:LISTEN >/dev/null; then echo "Port in use" >&2; exit 1; fi
"$server" -m "$PWD/model.gguf" --host 127.0.0.1 --port 11434 --alias qwen3.5-4b \
  -ngl 0 -t 3 -tb 3 -np 1 -c 8192 --temp 0 --seed 252 --jinja \
  --reasoning on --reasoning-format deepseek --reasoning-budget 768 > model.log 2>&1 &
model_pid=$!
stop() {
  grep -E "prompt eval time|eval time|total time|POST /v1/chat/completions" model.log | tail -12 || true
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
