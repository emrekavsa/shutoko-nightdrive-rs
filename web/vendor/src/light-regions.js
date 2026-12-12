export const WORLD_LIGHT_REGIONS = ["shutoko", "bayshore", "yokohane", "mirai", "shibuyashinjuku", "bridges"];
export const WORLD_LIGHT_REGION_LABELS = {
  shutoko: "Shutoko / C1",
  bayshore: "Bayshore",
  yokohane: "Yokohane",
  mirai: "Minato Mirai",
  shibuyashinjuku: "Shibuya / Shinjuku",
  bridges: "Bridges",
};
export const WORLD_LIGHT_REGION_IDS = Object.fromEntries(WORLD_LIGHT_REGIONS.map((name, index) => [name, index]));

export function assignLightRegions(lights, tiles, tileSize) {
  return lights.map((light, sourceId) => {
    const [x, , z] = light.position;
    const tile = tiles[`${Math.floor(x / tileSize)}_${Math.floor(z / tileSize)}`];
    return { ...light, sourceId, region: tile?.region ?? "shutoko" };
  });
}
