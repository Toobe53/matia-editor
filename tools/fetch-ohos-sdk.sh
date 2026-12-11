#!/usr/bin/env bash
# 拉取并解压 DevEco/HarmonyOS SDK（不入库；由 CI secret 提供地址）
set -euo pipefail
URL="${1:?用法: fetch-ohos-sdk.sh <SDK_URL>}"
DEST="${DEVECO_SDK_HOME:-$HOME/ohos-sdk}"
mkdir -p "$DEST"
echo "下载 SDK → $DEST"
curl -fL --retry 3 --connect-timeout 20 -o /tmp/ohos-sdk.zip "$URL"
unzip -q -o /tmp/ohos-sdk.zip -d "$DEST"
rm -f /tmp/ohos-sdk.zip
echo "SDK 就绪：$DEST"
