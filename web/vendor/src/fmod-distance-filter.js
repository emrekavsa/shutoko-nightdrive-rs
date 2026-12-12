/* Algorithm port of Firelight Technologies'
 * fmod_distance_filter.cpp (2004-2021). Copyright (c), Firelight Technologies Pty, Ltd 2004-2021.
 * Original max-distance/frequency and DSP placement are restored from the source bank.
 * Uses the callback API demonstrated by the official HTML5 dsp_custom.js.
 */
export function sourceDistanceFilter(F) {
  const states = [];
  const f32 = Math.fround, PI = f32(Math.PI), stats = { creates: 0, reads: 0, frames: 0, data: 0, errors: [] };
  let jitter = f32(1e-20);
  const timeConstants = (s) => {
    const factor = s.distance >= s.maxDistance ? 1 : f32(s.distance / s.maxDistance);
    const inverse = f32(1 - factor);
    const lp = f32(s.frequency + f32(f32(inverse * inverse) * f32(22000 - s.frequency)));
    const hp = f32(10 + f32(f32(factor * factor) * f32(s.frequency - 10)));
    const dt = f32(1 / s.rate), threshold = f32(s.rate / PI);
    const rc = (cutoff) => f32(1 / f32(f32(2 * PI) * cutoff));
    s.targetLP = lp >= 22000 ? 1 : lp <= threshold ? f32(dt / f32(rc(lp) + dt))
      : f32(f32(0.666666667) + f32(f32(lp - threshold) / f32(3 * f32(22000 - threshold))));
    s.targetHP = hp >= 22000 ? 0 : hp <= threshold ? f32(rc(hp) / f32(rc(hp) + dt))
      : f32(f32(22000 - hp) / f32(3 * f32(22000 - threshold)));
    s.ramp = 256;
  };
  const reset = (s) => {
    s.currentLP = s.targetLP; s.currentHP = s.targetHP; s.ramp = 0;
    s.lp1.fill(0); s.lp2.fill(0); s.hp.fill(0);
  };
  const create = (state) => {
    const rate = {};
    const result = state.functions.getsamplerate(state, rate);
    if (result !== F.OK) return result;
    const s = { rate: rate.val, maxDistance: 20, frequency: 1500, distance: 0,
      lp1: new Float32Array(8), lp2: new Float32Array(8), hp: new Float32Array(8) };
    timeConstants(s); reset(s); state.plugindata = s; states.push(s); stats.creates++;
    return F.OK;
  };
  const read = (state, input, output, length, channels, outputChannels) => {
    const s = state.plugindata;
    if (channels > 8 || outputChannels !== channels) return F.ERR_INVALID_PARAM;
    let lp = s.currentLP, hp = s.currentHP;
    const dl = s.ramp ? f32(f32(s.targetLP - lp) / s.ramp) : 0;
    const dh = s.ramp ? f32(f32(s.targetHP - hp) / s.ramp) : 0;
    for (let frame = 0; frame < length; frame++) {
      if (s.ramp && --s.ramp) { lp = f32(lp + dl); hp = f32(hp + dh); }
      else if (!s.ramp) { lp = s.targetLP; hp = s.targetHP; }
      for (let ch = 0; ch < channels; ch++) {
        const at = frame * channels + ch;
        const sample = F.getValue(input + at * 4, "float");
        const lp1 = f32(s.lp1[ch] + f32(lp * f32(f32(sample + jitter) - s.lp1[ch])));
        const lp2 = f32(s.lp2[ch] + f32(lp * f32(lp1 - s.lp2[ch])));
        const y = f32(hp * f32(f32(s.hp[ch] + lp2) - s.lp2[ch]));
        s.lp1[ch] = lp1; s.lp2[ch] = lp2; s.hp[ch] = y;
        F.setValue(output + at * 4, y, "float");
      }
      jitter = -jitter;
    }
    s.currentLP = lp; s.currentHP = hp;
    stats.reads++; stats.frames += length;
    return F.OK;
  };
  const setFloat = (state, index, value) => {
    if (index === 0) state.plugindata.maxDistance = value;
    else if (index === 1) state.plugindata.frequency = value;
    else return F.ERR_INVALID_PARAM;
    timeConstants(state.plugindata); return F.OK;
  };
  const getFloat = (state, index, value, string) => {
    if (index !== 0 && index !== 1) return F.ERR_INVALID_PARAM;
    value.val = index === 0 ? state.plugindata.maxDistance : state.plugindata.frequency;
    if (string) string.val = String(value.val);
    return F.OK;
  };
  const setData = (state, index, data, length) => {
    if (index !== 2) return F.ERR_INVALID_PARAM;
    stats.data++;
    if (!stats.dataShape) stats.dataShape = { type: typeof data, keys: data && Object.keys(data), length };
    let position = data?.relative?.position;
    if (!position && typeof data === "number" && length >= 12)
      position = { x: F.getValue(data, "float"), y: F.getValue(data + 4, "float"), z: F.getValue(data + 8, "float") };
    if (!position) { stats.errors.push("Unsupported 3D data shape"); return F.ERR_INVALID_PARAM; }
    const { x, y, z } = position;
    state.plugindata.distance = f32(Math.sqrt(f32(f32(f32(x * x) + f32(y * y)) + f32(z * z))));
    timeConstants(state.plugindata); return F.OK;
  };
  const float = (name, label, min, max, def) => {
    const p = F.DSP_PARAMETER_DESC(); p.type = F.DSP_PARAMETER_TYPE_FLOAT;
    p.name = name; p.label = label; p.description = "Source Distance Filter parameter";
    p.floatdesc.min = min; p.floatdesc.max = max; p.floatdesc.defaultval = def;
    p.floatdesc.mapping = { type: F.DSP_PARAMETER_FLOAT_MAPPING_TYPE_LINEAR };
    return p;
  };
  const spatial = F.DSP_PARAMETER_DESC(); spatial.type = F.DSP_PARAMETER_TYPE_DATA;
  spatial.name = "3D Attributes"; spatial.label = ""; spatial.description = "";
  spatial.datadesc.datatype = F.DSP_PARAMETER_DATA_TYPE_3DATTRIBUTES;
  const description = F.DSP_DESCRIPTION();
  description.name = "FMOD Distance Filter"; description.version = 0x00010000; description.pluginsdkversion = 110;
  description.numinputbuffers = description.numoutputbuffers = 1;
  description.create = create; description.release = () => F.OK;
  description.reset = (state) => { reset(state.plugindata); return F.OK; };
  description.read = read; description.setparameterfloat = setFloat;
  description.getparameterfloat = getFloat; description.setparameterdata = setData;
  description.getparameterdata = () => F.ERR_INVALID_PARAM;
  description.shouldiprocess = null;
  description.numparameters = 3;
  description.paramdesc = [float("Max Dist", "", 0, 10000, 20), float("Frequency", "Hz", 10, 22000, 1500), spatial];
  return { description, stats, callbacks: { create, read, setFloat, getFloat, setData, reset },
    setDistance(distance) {
      const value = f32(Math.max(0, distance));
      for (const state of states) if (state.distance !== value) { state.distance = value; timeConstants(state); }
    },
  };
}
