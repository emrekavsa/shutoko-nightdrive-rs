// Yalnız yerel geliştirme: ?bench=1 ile açılır. Oyunu başlat (Oyna), kıpırdama; ölçüm kendiliğinden koşar.
// draw_mask ile parça kapatıp GPU ms (main-pass/_gpu-span) farkını turlar arası medyanla verir.
const CFG = [["map opak", 1], ["gökyüzü", 2], ["bulut", 4], ["şeffaf harita", 8], ["trafik", 16],
  ["araç gövde", 32], ["araç geri kalan", 64], ["aynalar", 4096], ["bloom", 128], ["sslr/ssao", 2048],
  ["araç:lamba döngüsü", 65536], ["araç:env+clearcoat", 131072], ["araç:farlar", 262144], ["araç:opsiyonel doku", 524288], ["araç:ortam difüz", 1048576],
  ["ESKİ lamba yolu (kıyas)", 2097152]];
const ROUNDS = 6, SAMPLES = 20;
const med = (a) => { const s = [...a].sort((x, y) => x - y); return s[s.length >> 1]; };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

export async function runBench(engine) {
  const box = document.createElement("pre");
  box.style.cssText = "position:fixed;left:8px;top:8px;z-index:99999;background:#000c;color:#9f9;font:12px/1.35 monospace;padding:10px;max-width:92vw;white-space:pre-wrap;pointer-events:none";
  document.body.appendChild(box);
  const say = (t) => { box.textContent = t; };
  engine.gpu_profile(true);
  say("BENCH: oyunu başlat (Oyna). Başladıktan sonra hiçbir tuşa/fareye dokunma.");
  const frames = () => JSON.parse(engine.gpu_profile_json()).frames;
  while (frames() < 40) await wait(500);
  say("BENCH: ısınıyor (10 sn)… dokunma");
  await wait(10000);

  async function meas(mask) {
    engine.set_draw_mask(mask);
    await wait(700);
    const m = [], t = [];
    let last = frames();
    const t0 = Date.now();
    while (m.length < SAMPLES && Date.now() - t0 < 8000) {
      await wait(30);
      const j = JSON.parse(engine.gpu_profile_json());
      if (j.frames !== last) {
        last = j.frames;
        const a = j.passes.find((x) => x[0] === "main-pass");
        const s = j.passes.find((x) => x[0] === "_gpu-span");
        if (a && s) { m.push(a[2]); t.push(s[2]); }
      }
    }
    return { main: med(m), span: med(t), n: m.length };
  }

  const R = [];
  for (let r = 0; r < ROUNDS; r++) {
    say(`BENCH: tur ${r + 1}/${ROUNDS} … dokunma`);
    const row = { cfg: {} };
    const b0 = await meas(0);
    for (const [n, m] of [...CFG].sort(() => Math.random() - 0.5)) row.cfg[n] = await meas(m);
    const b1 = await meas(0);
    row.b = [(b0.main + b1.main) / 2, (b0.span + b1.span) / 2];
    row.drift = Math.abs(b0.main - b1.main);
    R.push(row);
  }
  engine.set_draw_mask(0);

  const out = CFG.map(([n]) => {
    const g = R.map((r) => r.b[0] - r.cfg[n].main);
    const s = R.map((r) => r.b[1] - r.cfg[n].span);
    return { parca: n, main: +med(g).toFixed(2), min: +Math.min(...g).toFixed(2), max: +Math.max(...g).toFixed(2),
      toplam: +med(s).toFixed(2), guvenilir: Math.min(...g) > 0.3 ? "EVET" : "hayir" };
  }).sort((a, b) => b.main - a.main);

  const base = R.map((r) => r.b[0]);
  const spanBase = R.map((r) => r.b[1]);
  const drift = med(R.map((r) => r.drift));
  const optParam = new URLSearchParams(location.search).get("opt");
  const optLabel = optParam === null || optParam.trim() === "" ? "extra (varsayılan, mask=63)" : optParam.trim();
  const lines = [
    `opt: ${optLabel}`,
    `BENCH BİTTİ — baseline main-pass ${med(base).toFixed(2)} ms (tur: ${base.map((x) => x.toFixed(1)).join(", ")})`,
    `baseline toplam GPU ${med(spanBase).toFixed(2)} ms · tur içi sapma ${drift.toFixed(2)} ms ${drift > 0.8 ? "(YÜKSEK: termal/gürültü, güvenme)" : "(iyi)"}`,
    "",
    "parça              main   min    max    toplam  güvenilir",
    ...out.map((o) => `${o.parca.padEnd(18)} ${String(o.main).padStart(5)} ${String(o.min).padStart(6)} ${String(o.max).padStart(6)} ${String(o.toplam).padStart(7)}  ${o.guvenilir}`),
  ];
  say(lines.join("\n"));
  pre_result(lines);
  console.log(lines.join("\n"));
  console.table(out);
  window.__benchResult = { out, base, spanBase, drift };
  box.style.pointerEvents = "auto";
  box.title = "Tıkla = kapat";
  box.onclick = () => box.remove();
}
function pre_result() {}
