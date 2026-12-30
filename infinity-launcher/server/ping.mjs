// Estado de un servidor de Minecraft (protocolo Server List Ping).
import net from "node:net";
import dns from "node:dns/promises";
const varint = n => { const out = []; do { let b = n & 127; n >>>= 7; out.push(n ? b | 128 : b); } while (n); return Buffer.from(out); };
const packet = (...parts) => { const b = Buffer.concat(parts); return Buffer.concat([varint(b.length), b]); };
function read(buf, at) { let n = 0; for (let i = 0; i < 5; i++) { if (at + i >= buf.length) return null; n |= (buf[at + i] & 127) << (7 * i); if (!(buf[at + i] & 128)) return [n, at + i + 1]; } return null; }
const cache = new Map();
export async function status(address) {
  const hit = cache.get(address);
  if (hit && hit.until > Date.now()) return hit.value;
  let [host, port] = address.split(":");
  if (!port) { try { const [srv] = await dns.resolveSrv(`_minecraft._tcp.${host}`); host = srv.name; port = srv.port; } catch { port = 25565; } }
  const value = await new Promise(done => {
    const socket = net.connect({ host, port: +port });
    let data = Buffer.alloc(0);
    const end = v => { clearTimeout(timer); socket.destroy(); done(v); };
    const timer = setTimeout(() => end({ online: false }), 4000);
    socket.on("error", () => end({ online: false }));
    socket.on("close", () => end({ online: false }));
    socket.on("connect", () => {
      const name = Buffer.from(host), p = Buffer.alloc(2); p.writeUInt16BE(+port);
      socket.write(packet(varint(0), varint(767), varint(name.length), name, p, varint(1)));
      socket.write(packet(varint(0)));
    });
    socket.on("data", chunk => {
      data = Buffer.concat([data, chunk]);
      if (data.length > 200000) return end({ online: false });
      const size = read(data, 0); if (!size || data.length < size[1] + size[0]) return;
      const id = read(data, size[1]), len = id && read(data, id[1]); if (!len) return end({ online: false });
      try { const j = JSON.parse(data.subarray(len[1], len[1] + len[0])); end({ online: true, players: j.players?.online ?? 0, max: j.players?.max ?? 0 }); } catch { end({ online: false }); }
    });
  });
  cache.set(address, { value, until: Date.now() + 30000 });
  return value;
}
