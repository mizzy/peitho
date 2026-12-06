# A valid default for BuildKit's FROM check; scratch cannot execute the RUN below.
# scripts/pptx-e2e.sh always supplies the pinned base from render-image.txt.
ARG RENDER_BASE=scratch
FROM ${RENDER_BASE}

ARG DEBIAN_SNAPSHOT
RUN test -n "${DEBIAN_SNAPSHOT}" && test "${DEBIAN_SNAPSHOT}" != REPLACE_ME \
    && rm -f /etc/apt/sources.list /etc/apt/sources.list.d/* \
    && printf 'Acquire::Check-Valid-Until "false";\n' > /etc/apt/apt.conf.d/99snapshot \
    && printf 'deb https://snapshot.debian.org/archive/debian/%s/ bookworm main\ndeb https://snapshot.debian.org/archive/debian-security/%s/ bookworm-security main\n' \
        "${DEBIAN_SNAPSHOT}" "${DEBIAN_SNAPSHOT}" > /etc/apt/sources.list \
    && apt-get -o Acquire::Retries=3 update \
    && apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
        ca-certificates chromium libreoffice-impress poppler-utils libxml2-utils \
        fontconfig fonts-noto-core fonts-noto-cjk fonts-noto-mono gosu procps \
        woff2 \
    && rm -rf /var/lib/apt/lists/*

COPY entrypoint.sh /usr/local/bin/pptx-e2e-entrypoint
RUN chmod 755 /usr/local/bin/pptx-e2e-entrypoint
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/target HOME=/tmp/peitho-home \
    LC_ALL=C.UTF-8 TZ=UTC PEITHO_CHROME_PATH=/usr/bin/chromium
WORKDIR /workspace/peitho
ENTRYPOINT ["/usr/local/bin/pptx-e2e-entrypoint"]
