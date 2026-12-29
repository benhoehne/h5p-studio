// Checks <file>.sig against the updater public key in tauri.conf.json, as an installed app does before it updates.
// Also checks the version in the signed comment.   node scripts/verify-updater-signature.mjs <file> <version>
import { readFileSync } from "node:fs";
import { createHash, createPublicKey, verify } from "node:crypto";

const [file, version] = process.argv.slice(2);
if (!file || !version) throw new Error("usage: verify-updater-signature.mjs <file> <version>");
const b64 = (s) => Buffer.from(s, "base64");
const conf = JSON.parse(readFileSync(new URL("../crates/app-tauri/tauri.conf.json", import.meta.url)));
// minisign: "Ed" + key id (8 bytes) + Ed25519 key / signature; "ED" signatures cover the BLAKE2b hash of the file.
const pub = b64(b64(conf.plugins.updater.pubkey).toString().split("\n")[1]);
const lines = b64(readFileSync(`${file}.sig`, "utf8").trim()).toString().split("\n");
const sig = b64(lines[1]);
const comment = lines[2].replace("trusted comment: ", "");
const key = createPublicKey({
  key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), pub.subarray(10)]),
  format: "der",
  type: "spki",
});
const fail = (why) => {
  console.error(`updater signature of ${file}: ${why}`);
  process.exit(1);
};
if (!sig.subarray(2, 10).equals(pub.subarray(2, 10))) fail("made with a different key than the app trusts");
let data = readFileSync(file);
if (sig.subarray(0, 2).toString() === "ED") data = createHash("blake2b512").update(data).digest();
if (!verify(null, data, key, sig.subarray(10))) fail("does not match the file");
if (!verify(null, Buffer.concat([sig.subarray(10), Buffer.from(comment)]), key, b64(lines[3]))) fail("comment was changed");
if (!comment.split("\t").includes(`version:${version}`)) fail(`not signed for version ${version}`);
console.log(`updater signature ok: ${file.split("/").pop()} (version ${version})`);
