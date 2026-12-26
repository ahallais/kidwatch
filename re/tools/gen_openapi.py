"""Build an OpenAPI 3.1 spec of the 360 Kids Watch cloud API.

Inputs: re/endpoints_raw.txt (from endpoints.py) and the jadx sources (for constants and JSON models).
Usage:  python3 -I re/tools/gen_openapi.py re/src/sources re/endpoints_raw.txt > re/openapi.yaml

Parameters are what the app puts into the request *before* encryption (see the spec description).
"""
import os
import re
import sys

import yaml

SRC, RAW = sys.argv[1], sys.argv[2]

# ------------------------------------------------------------------ source index
files = {}
for dp, _, fs in os.walk(SRC):
    for f in fs:
        if f.endswith(".java"):
            files.setdefault(f[:-5], []).append(os.path.join(dp, f))

_cache = {}
def read(p):
    if p not in _cache:
        _cache[p] = open(p, encoding="utf-8", errors="replace").read()
    return _cache[p]

def const(cls, name):
    """Value of `static final String name` in class `cls` (simple name)."""
    for p in files.get(cls, []):
        m = re.search(r'static final String ' + re.escape(name) + r' = "([^"]*)"', read(p))
        if m:
            return m.group(1)
    return None

# ------------------------------------------------------------------ hand-written knowledge (see NOTES.md)
SUMMARY = {
    "login/postIndex": "Log in with phone number + password (password = md5 hex). Returns qid/token/secret used for key derivation.",
    "login/postRegister": "Create an account (needs an SMS verify_code).",
    "login/postReset": "Reset the password with a verification code.",
    "loginV2/captcha": "Captcha image for registration / password reset. The app loads this URL (encrypted GET query) straight into an ImageView.",
    "loginV2/emailCaptcha": "Request an e-mail verification code (salted key derivation).",
    "loginV2/postCode": "Verify an SMS code.",
    "loginV2/postEmailCode": "Verify an e-mail code (salted key derivation).",
    "parents/kids": "List the watches bound to the account.",
    "parents/logout": "Log out.",
    "parents/getmsg": "Pull the newest chat messages: send msg_id=0 (checked live: any other msg_id gets an empty list). The app sends msg_type=\"27,28,29,37,38,39\" and length=100; msg_type=10001 gives the call signalling.",
    "parents/setPushId": "Register an FCM push token.",
    "kids/getinfo": "Watch details and capabilities (cloud_conf.ability.a_*) / settings (cloud_conf.state.s_*).",
    "kids/lastpos": "Last known position and battery (b_r) of a watch. Live: locate_time is in seconds; label = full address.",
    "kids/currentpos": "Ask the watch to locate now. Ack only; the fix arrives by push (business_type 310) or via kids/lastpos. errcode 11 when the watch is off or has no network.",
    "kids/continuouspos": "Switch high-frequency tracking on/off.",
    "kids/historypos": "Positions for one day. info_date is accepted as yyyy-MM-dd and as yyyyMMdd (checked live).",
    "kids/geocode": "Reverse-geocode a point.",
    "kids/correct": "Report a corrected position.",
    "kids/sportinfo": "Today's steps.",
    "kids/weekstep": "Steps for the last week.",
    "kids/version": "Latest firmware available for the watch: RomInfoBean {version, log (changelog), timestamp}. The installed version is DeviceBean.ver; the app shows 'new version' when version > ver. Read-only: does not start an update.",
    "settings/ota/updatestate": "Automatic firmware update on/off (state 1/0). Mirrors cloud_conf.state.s_ota; only shown when cloud_conf.ability.a_ota == 1.",
    "settings/ota/update": "Firmware update over Wi-Fi only on/off (switch 1/0). Mirrors cloud_conf.state.s_ota_wifionly; only shown when cloud_conf.ability.a_ota_wifi == 1.",
    "remotecontrol/buzzing": "Make the watch ring (find my watch); time = seconds.",
    "remotecontrol/monitor": "The watch silently calls phone_number back (listen-in).",
    "remotecontrol/restart": "Reboot the watch.",
    "remotecontrol/shutdown": "Power off the watch.",
    "remotecontrol/wifilist": "Ask the watch to scan for Wi-Fi networks. Answers a seq and an empty list; the scan comes back as a push (business_type 40) only, not through parents/getmsg (checked live). errcode 11 when the watch is offline.",
    "settings/wifi/query": "Wi-Fi networks saved on the watch (ssid, password, security_type, state). Meaning of `state` unknown: possibly the connected network. No IP field anywhere in the API.",
    "settings/wifi/add": "Save a Wi-Fi network on the watch (security_type \"OPEN\" = no password).",
    "settings/wifi/update": "Change a saved Wi-Fi network (id from settings/wifi/query).",
    "settings/wifi/delete": "Remove a saved Wi-Fi network (id from settings/wifi/query).",
    "remotecontrol/record": "Ask the watch to record an audio clip.",
    "groupmember/query": "Members of a watch's family group (group_id = device id): the people it has as contacts (member_type 1, member_id = qid) and the watch (2). Checked live.",
    "family/query": "The watch's contact list with phone numbers (member_list), plus pending friend and follow requests. Checked live.",
    "group/query": "Chat groups of the account (family group per watch; group_id = device id). Live: no member list in the answer.",
    "userchat/sendphrase": "Send a text to a chat: to a family group (target = group_id = device id, target_type 0) or to the watch alone (target = device id, target_type 2; checked live).",
    "userchat/sendemoticon": "Send a sticker (emoticon_id; 1001 to 1024 for a watch with a_emoticon_type 3). Target as for userchat/sendphrase.",
    "userchat/sendvoice": "Send a voice message (body = encrypted AMR-NB file, sent as application/octet-stream; duration in seconds, 15 s at most). Target as for userchat/sendphrase. Answers voice_key.",
    "userchat/sendimage": "Send a picture (body = encrypted JPEG, sent as application/octet-stream; image_format=jpg). Target as for userchat/sendphrase.",
    "userchat/fetchvoice": "Download a voice message by voice_key (is_fun_voice=0). Live: the AMR-NB file comes in clear.",
    "userchat/fetchimage": "Download a picture by image_key or small_image_key. Live: a JPEG, in clear.",
    "parents/sendMessage": "Call signalling to a watch: business_type=10001, offline=1, expire_time=4320, target_type=2, target_id=device id, content=base64 of the JSON (cmd 11 invite, 12 answer, 15 hang up). errcode 11 when the watch is offline. The watch's own messages are read with parents/getmsg msg_type=10001.",
    "subscribed/allmessage": "Pull channel/system messages newer than msg_id.",
}
# Request body = the file, AES-encrypted with the request key/iv (u7.b#o); params go in the encrypted query.
UPLOADS = {"kids/seticon", "parents/setIcon", "family/uploadicon", "customGroup/setIcon", "userchat/sendimage", "userchat/sendvoice"}
# Responses that are files, not JSON.
BINARY = {"loginV2/captcha": "image/*", "userchat/fetchimage": "image/*", "userchat/fetchvoice": "application/octet-stream"}
FORCE_GET = {"loginV2/captcha"}
PARAM_HINTS = {
    "device_id": "Watch id from parents/kids.",
    "password": "md5 hex of the clear password.",
    "password_confirm": "md5 hex of the clear password.",
    "country_code": "Phone prefix, e.g. \"+33\".",
    "phone_number": "National number without prefix.",
    "time_zone": "IANA zone, e.g. Europe/Paris.",
    "user_lang": "lang_COUNTRY, e.g. fr_FR.",
    "info_date": "Day to fetch, yyyy-MM-dd (yyyyMMdd is accepted too).",
    "msg_id": "The phone app sends the last message id it has seen. parents/getmsg only answers with 0 (the newest `length` messages); with any other value its list is empty (checked live).",
    "target": "Who gets it: the group_id (= device id) of a family group, the device id of a watch, or the qid of a person.",
    "target_type": "0 = family group, 4 = custom group, 2 = a watch alone, 1 = a person with the app (a watch's id with 1 gets error 2).",
    "lat": "Latitude (WGS-84 outside China, unconfirmed).",
    "lng": "Longitude.",
}

# ------------------------------------------------------------------ parse endpoints_raw.txt
endpoints = []
lines = open(RAW, encoding="utf-8").read().split("\n")
for i, l in enumerate(lines):
    m = re.match(r"^([a-z][a-zA-Z0-9]*(?:/[a-zA-Z0-9_]+)+)\s+(\S+)", l)
    if not m:
        continue
    path, mode = m.groups()
    params_line = lines[i + 1].split("params:", 1)[1].strip()
    resp_line = lines[i + 2].split("resp:", 1)[1]
    resp, _, where = resp_line.partition("@")
    params = []
    # split on ", name=" boundaries (values may contain commas inside parentheses)
    for pm in re.finditer(r"([A-Za-z0-9_.]+)=(.*?)(?=, [A-Za-z0-9_.]+=|$)", params_line):
        key, expr = pm.group(1), pm.group(2)
        if "." in key:  # Class.CONSTANT
            cls, name = key.rsplit(".", 1)
            key = const(cls, name) or {"MtcConfPwdKey": "password"}.get(name) or key
        params.append((key, expr))
    endpoints.append(dict(path=path, mode=mode, params=params,
                          resp=[r.strip() for r in resp.split(",") if r.strip()], where=where.strip()))

def ptype(expr):
    e = expr.strip()
    if re.match(r"^-?\d+$", e) or "Integer.valueOf" in e:
        return {"type": "integer"}
    if "Long.valueOf" in e:
        return {"type": "integer", "format": "int64"}
    if "Double.valueOf" in e or "Float.valueOf" in e:
        return {"type": "number"}
    if "Boolean.valueOf" in e:
        return {"type": "boolean"}
    return {"type": "string"}

# ------------------------------------------------------------------ JSON models
schemas = {}
PRIM = {"String": {"type": "string"}, "int": {"type": "integer"}, "Integer": {"type": "integer"},
        "long": {"type": "integer", "format": "int64"}, "Long": {"type": "integer", "format": "int64"},
        "double": {"type": "number"}, "Double": {"type": "number"}, "float": {"type": "number"},
        "Float": {"type": "number"}, "boolean": {"type": "boolean"}, "Boolean": {"type": "boolean"}}
GENERIC_JSON = {"p", "JsonObject", "JsonElement", "Object", "Map", "HashMap"}

def type_schema(t):
    t = t.strip().split(".")[-1] if "<" not in t else t.strip()
    mm = re.match(r"(?:java\.util\.)?(?:Hash)?Map<\s*String\s*,\s*(.+)>$", t)
    if mm:
        return {"type": "object", "additionalProperties": type_schema(mm.group(1))}
    m = re.match(r"(?:java\.util\.)?(?:List|ArrayList)<(.+)>$", t)
    if m:
        return {"type": "array", "items": type_schema(m.group(1))}
    if t.endswith("[]"):
        return {"type": "array", "items": type_schema(t[:-2])}
    base = t.split(".")[-1]
    if base in PRIM:
        return dict(PRIM[base])
    if base in GENERIC_JSON or len(base) <= 2:  # obfuscated gson JsonElement & co
        return {"type": "object", "description": "free-form JSON"}
    if bean(base):
        return {"$ref": f"#/components/schemas/{base}"}
    return {"type": "object", "description": f"{base} (not resolved)"}

FIELD = re.compile(r'@(?:n9\.)?b\((?:value = )?("[^"]*"|[\w.]+)[^)]*\)\s*\n\s*(?:private|public|protected)?\s*(?:final )?([\w.<>, \[\]]+?)\s+(\w+)\s*[;=]')

def bean(name):
    """Register components/schemas/name. Returns True if the class has Gson fields."""
    if name in schemas:
        return True
    for p in files.get(name, []):
        src = read(p)
        cm = re.search(r"class " + name + r"\b([^{]*)\{", src)
        if not cm:
            continue
        fields = list(FIELD.finditer(src))
        ext = re.search(r"extends ([\w.]+)", cm.group(1))
        parent = ext.group(1).split(".")[-1] if ext else None
        if not fields and parent not in ("RetBaseBean",):
            continue
        schemas[name] = {}  # placeholder against recursion
        props = {}
        for f in fields:
            key = f.group(1)
            if key.startswith('"'):
                key = key.strip('"')
            else:
                cls, _, cn = key.rpartition(".")
                key = const(cls or name, cn) or (re.search(r'static final String ' + re.escape(cn) + r' = "([^"]*)"', src) or [None, cn])[1]
            props[key] = type_schema(f.group(2))
        s = {"type": "object", "properties": props, "x-java-class": p.replace(SRC + "/", "")}
        if parent == "RetBaseBean":
            s = {"allOf": [{"$ref": "#/components/schemas/RetBaseBean"}, s]}
        elif parent and parent != "j" and bean(parent):
            s = {"allOf": [{"$ref": f"#/components/schemas/{parent}"}, s]}
        schemas[name] = s
        return True
    return False

schemas["RetBaseBean"] = {
    "type": "object",
    "description": "Envelope present in every response.",
    "properties": {
        "errcode": {"type": "integer", "description": "100 = OK, 1 = token invalid/expired (also: undecryptable request), 2 = bad parameter, 3 = invalid device id, 8 = device does not exist, 80 = clock skew (see time)"},
        "errmsg": {"type": "string", "description": "Localised by Accept-Language."},
        "time": {"type": "integer", "format": "int64", "description": "Server time (ms); sent with errcode 80."},
        "retcode": {"type": "integer", "description": "Seen in live responses (1 on error)."},
    },
    "required": ["errcode"],
}
schemas["EncryptedParams"] = {
    "type": "object",
    "description": "What actually travels on the wire. The documented parameters are urlencoded, AES-encrypted and sent as `p`.",
    "properties": {
        "token": {"type": "string", "description": "Session token ('' before login)."},
        "seed": {"type": "string", "description": "md5 of 16 random bytes in uppercase hex."},
        "id": {"type": "string", "description": "md5(devid)."},
        "ts": {"type": "string", "description": "Client time in ms + server offset."},
        "p": {"type": "string", "description": "base64(AES-256-CBC(key, iv, urlencode(params + ts + seed + m2)))."},
    },
}

# ------------------------------------------------------------------ paths
DESCRIPTION = """\
**Unofficial**: reconstructed from the Android app *Safety Watch* 3.3.4 (`com.qihoo.kids.watch.intl`),
used by 360 / Botslab kids watches such as the E3 Pro. Not affiliated with Qihoo 360 or Botslab.

Generated by `re/tools/gen_openapi.py` from static analysis. Parameter lists come from the call sites found
in the decompiled code and may be incomplete. Checked against the real global server (2026-12-22 to 2026-12-26,
one account, one E3 Pro watch): `login/postIndex`, `parents/kids`, `kids/lastpos`, `kids/historypos`, `kids/currentpos`,
`kids/sportinfo`, `group/query`, `groupmember/query`, `family/query`, `parents/getmsg`, `subscribed/allmessage`, `userchat/sendphrase`,
`userchat/fetchvoice`, `userchat/fetchimage`, `parents/sendMessage` (call signalling) and `remotecontrol/wifilist`;
their summaries say what was seen. Everything else is static analysis only.
See `re/NOTES.md`.

## Wire format (applies to every operation)
The parameters documented per operation are **not sent in clear**. The client adds `ts`, `seed` and `m2` (= devid)
to them, url-encodes them, encrypts the result and sends:

| field | GET | POST (form) |
|---|---|---|
| `token`, `seed`, `id`, `ts` | query | query |
| `p` | query | form body `p=…` |

```
cat(xs)  = sorted(xs) joined without separator
not logged in:  key = md5(cat(seed, md5(id[9:25]), md5(ts)))
                iv  = md5(cat(md5(seed), md5(id[16:25]), md5(ts)))[9:25]
logged in:      key = md5(cat(seed, token, secret, md5(qid), md5(ts)))
                iv  = md5(cat(md5(seed), md5(secret), md5(qid), md5(ts)))[9:25]
loginV2/captcha, loginV2/emailCaptcha, loginV2/postEmailCode: add "e1da8daa1a256165e30118ea144f6795" to both cat() lists
p = base64(AES/CBC/PKCS5(key as 32 ASCII bytes, iv as 16 ASCII bytes, params))
```
A response body is either plain JSON (`{…}`) or base64 ciphertext decrypted with the same key and IV.
Headers: `User-Agent: KidsV2-Android-3.3.4`, `Accept-Language: fr_FR`.

Reference implementation: `kidwatch-api` (Rust).
"""

paths = {}
seen_where = {}
for e in endpoints:
    if not e["resp"]:
        resp_schema = {"$ref": "#/components/schemas/RetBaseBean"}
    else:
        refs = []
        for r in e["resp"]:
            if r == "RetBaseBean" or bean(r):
                refs.append({"$ref": f"#/components/schemas/{r}"})
            else:
                refs.append({"$ref": "#/components/schemas/RetBaseBean", "description": f"{r} (model not resolved)"})
        resp_schema = refs[0] if len(refs) == 1 else {"oneOf": refs}
    method = "get" if e["mode"] == "GET" or e["path"] in FORCE_GET else "post"
    if e["path"] in BINARY:
        resp_schema = None
    props, seen = {}, set()
    for k, expr in e["params"]:
        if k in seen:
            continue
        seen.add(k)
        s = ptype(expr)
        lit = expr.strip().strip('"')
        if re.match(r"^-?\d+$", expr.strip()) or (expr.strip().startswith('"') and expr.strip().endswith('"')):
            s["example"] = int(lit) if lit.lstrip("-").isdigit() else lit
        desc = PARAM_HINTS.get(k, "")
        s["description"] = (desc + " " if desc else "") + f"App source: `{expr.strip()[:80]}`"
        props[k] = s
    tag = e["path"].split("/")[0]
    op = {
        "tags": [tag],
        "operationId": e["path"].replace("/", "_"),
        "summary": SUMMARY.get(e["path"], e["path"]),
        "description": f"Found at `{e['where']}`. Transport: {e['mode']}"
        + (" (multipart: params as text parts + encrypted file parts)" if e["mode"] == "MULTIPART" else "")
        + (". Uses the *salted* key derivation." if e["path"].startswith("loginV2/") and e["path"] != "loginV2/postCode" else "."),
        "responses": {"200": {"description": "Decrypted response", "content": {"application/json": {"schema": resp_schema}}}},
    }
    if e["path"] in BINARY:
        op["responses"]["200"] = {"description": "File content (voice clips may be AES-encrypted with the request key, unconfirmed)",
                                  "content": {BINARY[e["path"]]: {"schema": {"type": "string", "format": "binary"}}}}
    if e["path"].startswith(("login/", "loginV2/")):
        op["security"] = []
    params_schema = {"type": "object", "properties": props}
    if method == "get":
        op["parameters"] = [{"name": k, "in": "query", "schema": v, "description": v.get("description", "")} for k, v in props.items()]
        for prm in op["parameters"]:
            prm["schema"] = {kk: vv for kk, vv in prm["schema"].items() if kk != "description"}
    elif e["path"] in UPLOADS:
        op["parameters"] = [{"name": k, "in": "query", "schema": {kk: vv for kk, vv in v.items() if kk != "description"},
                             "description": v.get("description", "") + " (encrypted into the query `p`)"} for k, v in props.items()]
        op["requestBody"] = {"description": "The file (PNG/JPEG/AMR), AES-encrypted with the request key and IV.",
                             "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}}
        op["description"] += " Upload: params in the query, encrypted file as the raw body."
    else:
        ct = "multipart/form-data" if e["mode"] == "MULTIPART" else "application/x-www-form-urlencoded"
        op["requestBody"] = {"content": {ct: {"schema": params_schema}}}
    paths["/" + e["path"]] = {method: op}

spec = {
    "openapi": "3.1.0",
    "info": {"title": "360 Kids Watch cloud API (unofficial)", "version": "3.3.4-re1", "description": DESCRIPTION},
    "servers": [
        {"url": "https://m.kidswatch-eu.com/v2", "description": "Europe (eu1), the built-in default for FR"},
        {"url": "https://api.kidswatch-sg.com/v2", "description": "Global"},
    ],
    "tags": [{"name": t} for t in sorted({p.strip("/").split("/")[0] for p in paths})],
    "security": [{"sessionToken": []}],
    "paths": dict(sorted(paths.items())),
    "components": {
        "securitySchemes": {
            "sessionToken": {"type": "apiKey", "in": "query", "name": "token",
                             "description": "Token from login/postIndex. Requests must also be encrypted with keys derived from token/secret/qid (see the description)."}
        },
        "schemas": dict(sorted(schemas.items())),
    },
}

class Dumper(yaml.SafeDumper):
    pass
Dumper.ignore_aliases = lambda *a: True
def str_presenter(d, data):
    return d.represent_scalar("tag:yaml.org,2002:str", data, style="|" if "\n" in data else None)
Dumper.add_representer(str, str_presenter)
sys.stdout.write(yaml.dump(spec, Dumper=Dumper, sort_keys=False, allow_unicode=True, width=120))
