# G8 性能基准固定环境（开工决策 H4）
# 阈值是绝对数字，所以必须固定机器/镜像，否则跨环境不可比。
FROM rust:1.92-bookworm

RUN apt-get update && apt-get install -y --no-install-recommends \
      time hyperfine ca-certificates \
    && rm -rf /var/lib/apt/lists/*

# 记录基准环境
ENV BENCH_IMAGE_TAG="matia-bench:v1"
WORKDIR /w
CMD ["bash"]
