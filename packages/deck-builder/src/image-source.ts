// https://scryfall.com/docs/api/images — both shard digits repeat the
// printing id. Never follow a catalog-supplied URL or accept a caller's host.
export const CARD_IMAGE_ROUTE = "/api/card-images/";
const UUID = "[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}";
const SOURCE = new RegExp(`^https://cards\\.scryfall\\.io/(normal|small|large|art_crop)/(front|back)/([a-f0-9])/([a-f0-9])/(${UUID})\\.jpg\\?(\\d{1,12})$`);
export const FACE = new RegExp(`^(front|back)/(${UUID})@(\\d{1,12})$`);
export const MANAGED = new RegExp(`^(grid|art)/(front|back)/${UUID}@\\d{1,12}$`);

export function imageKey(value: string | undefined | null) {
  const m = value && SOURCE.exec(value);
  if (!m || m[5][0] !== m[3] || m[5][1] !== m[4]) return null;
  return `${m[1] === "art_crop" ? "art" : "grid"}/${m[2]}/${m[5]}@${m[6]}`;
}

export function imagePath(source: string, scope: "public" | "private") {
  const key = imageKey(source);
  return key ? CARD_IMAGE_ROUTE + scope + "/" + key : null;
}

export function scryfallImage(key: string, webp: boolean) {
  const [kind, face, printing] = key.split("/");
  const [id, version] = printing.split("@");
  const size = webp ? kind : kind === "art" ? "art_crop" : "normal";
  return `https://cards.scryfall.io/${size}/${face}/${id[0]}/${id[1]}/${id}.${webp ? "webp" : "jpg"}?${version}`;
}

// https://developers.google.com/speed/webp/docs/riff_container
export function validWebp(data: Buffer) {
  return data.length > 12 && data.toString("latin1", 0, 4) === "RIFF" && data.toString("latin1", 8, 12) === "WEBP"
    && data.readUInt32LE(4) + 8 === data.length;
}
