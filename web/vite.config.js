import { packageAssets } from "./package-assets.mjs";
import { defineConfig } from "vite";
import path from "node:path";
import fs from "node:fs";
import { spawn } from "node:child_process";

// Kişisel ayar snapshot'ı yalnız geliştirme sunucusunda (apply:"serve") ve .local/ içinden sunulur; build'e girmez.
const devPreferences = () => ({
  name: "nightdrive-dev-preferences",
  apply: "serve",
  configureServer(server) {
    server.middlewares.use("/__nightdrive/dev-preferences", (_req, res) => {
      const file = path.resolve(__dirname, ".local/settings-local.json");
      res.setHeader("content-type", "application/json");
      res.end(fs.existsSync(file) ? fs.readFileSync(file) : "{}");
    });
  },
});

// JS vite.config.mjs shutoko-music-probe birebir: aynı-origin sessiz prob + yardımcı
// otomatik başlatma (dev ve preview). Müzik yardımcısı sunucuyla birlikte başlar,
// kapanınca kapanır. Port doluysa (yardımcı zaten elle açıksa) sessizce çıkar.
function attachMusicHelper(server) {
  const helper = spawn(process.execPath, [path.resolve(__dirname, "public/now-playing/helper.mjs")], { stdio: "ignore" });
  helper.on("error", () => {});
  const stop = () => { try { helper.kill(); } catch {} };
  server.httpServer?.once("close", stop);
  process.once("exit", stop);
  server.middlewares.use("/__music-helper", async (_req, res) => {
    res.setHeader("Content-Type", "application/json");
    res.setHeader("Cache-Control", "no-store");
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 1500);
    try {
      const probe = await fetch("http://127.0.0.1:8794/media", {
        signal: controller.signal,
        headers: { Origin: "http://127.0.0.1:8781" },
      });
      const ct = probe.headers.get("content-type") || "";
      res.end(JSON.stringify({ up: probe.ok && ct.startsWith("application/x-ndjson") }));
      probe.body?.cancel?.().catch(() => {});
    } catch {
      res.end(JSON.stringify({ up: false }));
    } finally {
      clearTimeout(timeout);
    }
  });
}

const musicProbe = () => ({
  name: "shutoko-music-probe",
  configureServer: attachMusicHelper,
  configurePreviewServer: attachMusicHelper,
});

export default defineConfig({
  resolve: {
    alias: [
      { find: /^pako$/, replacement: path.resolve(__dirname, "vendor/pako/pako.mjs") },
    ],
  },
  plugins: [
    devPreferences(), musicProbe(),
    {
      name: "assettokavsa-production-assets",
      apply: "build",
      config: () => ({ build: { copyPublicDir: false } }),
      async writeBundle({ dir }) {
        await packageAssets(path.resolve(__dirname, "public"), dir);
      },
    },
    {
      name: "dev-only-pure-controls",
      apply: "build",
      transformIndexHtml: {
        order: "pre",
        handler: html => html.replace(/<button\b[^>]*data-pure-open="Pure(?:Config|Planner)"[^>]*>[\s\S]*?<\/button>/g, ""),
      },
    },
  ],
  server: {
    // public/ ~1.9 GB (haritalar, binlerce doku): izleyici sürekli CPU yiyip sunucuyu yavaşlatıyordu.
    watch: { ignored: ["**/public/**", "**/dist/**", "**/node_modules/**"] },
    fs: {
      allow: [
        path.resolve(__dirname, ".."),
      ],
    },
  },
});
