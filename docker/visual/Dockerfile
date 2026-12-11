# 视觉基线固定环境（ADR-0005 / ED26）
# 基线只能在本镜像内生成与校验；镜像 tag 记录在 baselines/MANIFEST.sha256 首行。
FROM rust:1.92-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
      poppler-utils \
      fontconfig \
      fonts-noto-cjk \
      fonts-noto-core \
      python3 \
      ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# 说明：字体版本与 poppler 版本决定像素输出，改动本文件 = 必须重新批准全部基线
ENV BASELINE_IMAGE_TAG="matia-visual:v1"
WORKDIR /w
CMD ["bash"]
