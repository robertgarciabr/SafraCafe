read -r U; read -r P
# Cópia LEGÍVEL da configuração do Stalwart (todos os objetos que o admin consegue ler), com senhas,
# segredos e chaves MASCARADOS. Roda NA VM; o usuário e a senha do admin chegam por stdin (nada de
# credencial fica na VM). Uso (da máquina do operador):
#   { head -n1 scripts/export_stalwart_config.sh; printf '%s\n%s\n' "$ADMIN_USER" "$ADMIN_PASS"; tail -n +2 scripts/export_stalwart_config.sh; } | ssh <vm> 'bash -s'
# Saída: /home/ronal/backups/stalwart-config/stalwart-config-<data>.json.gz (modo 600, guarda 14 dias).
# É referência para reconstruir a configuração; a restauração completa continua sendo o backup dos
# volumes (`backup_mail.sh`).
set -euo pipefail
DIR=/home/ronal/backups/stalwart-config
TS=$(date +%Y%m%d-%H%M%S)
sudo mkdir -p "$DIR"
OUT="$DIR/stalwart-config-$TS.json.gz"
sudo env U="$U" P="$P" OUT="$OUT" python3 - <<'PY'
import base64, gzip, json, os, re, subprocess, datetime

U, P, OUT = os.environ["U"], os.environ["P"], os.environ["OUT"]
AUTH = "Basic " + base64.b64encode(f"{U}:{P}".encode()).decode()
CT = "safracafe-mail-caddy-mail-1"


def dexec(args):
    return subprocess.run(["sudo", "docker", "exec", CT] + args, capture_output=True, check=False)


def http_get(path):
    r = dexec(["wget", "-q", "-O-", "--no-check-certificate", "--header", f"Authorization: {AUTH}",
               "--header", "Accept-Encoding: identity", f"https://stalwart:443{path}"])
    data = r.stdout
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    return json.loads(data)


def jmap(calls):
    body = json.dumps({"using": ["urn:ietf:params:jmap:core", "urn:stalwart:jmap"], "methodCalls": calls})
    subprocess.run(["sudo", "docker", "exec", "-i", CT, "sh", "-c", "cat > /tmp/zz-exp.json"], input=body.encode(), check=True)
    r = dexec(["wget", "-q", "-O-", "--no-check-certificate", "--header", f"Authorization: {AUTH}",
               "--header", "Content-Type: application/json", "--post-file", "/tmp/zz-exp.json", "https://stalwart:443/jmap/"])
    return json.loads(r.stdout)["methodResponses"]


SECRET_KEY = re.compile(r"(secret|password|passwd|token|apikey|api_key|privatekey|private_key|authorization)", re.I)


def scrub(x):
    if isinstance(x, dict):
        return {k: ("***" if SECRET_KEY.search(k) and isinstance(v, (str, int)) and v not in ("", None) else scrub(v)) for k, v in x.items()}
    if isinstance(x, list):
        return [scrub(i) for i in x]
    return x


schema = http_get("/api/schema")
names = sorted(n for n, o in schema["objects"].items()
               if n.startswith("x:") and "/" not in n and isinstance(o, dict) and o.get("type") in ("object", "singleton"))
result, errors = {}, {}
CHUNK = 8
for i in range(0, len(names), CHUNK):
    part = names[i:i + CHUNK]
    calls = [[f"{n}/get", {"accountId": "b", "ids": ["singleton"] if schema["objects"][n]["type"] == "singleton" else None}, n] for n in part]
    for name, resp in zip(part, jmap(calls)):
        if resp[0] == "error":
            errors[name] = resp[1].get("type", "erro")
        else:
            result[name] = scrub(resp[1].get("list", []))

doc = {
    "exportado_em": datetime.datetime.utcnow().isoformat() + "Z",
    "aviso": "Segredos, senhas e chaves mascarados (***). Referência de configuração; a restauração completa é o backup dos volumes.",
    "objetos": result,
    "nao_lidos": errors,
}
with gzip.open(OUT, "wt", encoding="utf-8") as f:
    json.dump(doc, f, ensure_ascii=False, indent=1)
os.chmod(OUT, 0o600)
print(f"export: {len(result)} tipos lidos, {len(errors)} sem acesso/edição -> {OUT}")
PY
sudo docker exec safracafe-mail-caddy-mail-1 rm -f /tmp/zz-exp.json
sudo find "$DIR" -name 'stalwart-config-*.json.gz' -mtime +14 -delete
