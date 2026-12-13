FROM node:22-bookworm-slim@sha256:bb1bfa8eeb0ecbb463fc52f1b689d147b73f53cc57ab6cf0d22eb27504e27070
WORKDIR /app
COPY scripts/serve-production.mjs scripts/activate-production.mjs scripts/verify-production-stage.mjs scripts/production-policy.mjs scripts/static-security.mjs ./scripts/
COPY web/l2pack.mjs web/l2pack-index.mjs web/asset-manifest.mjs web/client-release.mjs web/release-signature.mjs web/release-freshness.mjs web/http-transfer.mjs ./web/
USER 1000:1000
ENV L2_PRODUCTION_BIND=0.0.0.0
EXPOSE 8032
ENTRYPOINT ["node"]
CMD ["scripts/serve-production.mjs","/data/state","/data/trust/public.der"]
