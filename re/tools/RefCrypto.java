// Line-by-line copy of the app's crypto (r5.h#j/k/l, cg.b#c, f5.a#c, glide.d#t) to produce test vectors.
import java.net.URLEncoder;
import java.security.MessageDigest;
import java.util.*;
import javax.crypto.Cipher;
import javax.crypto.spec.*;

public class RefCrypto {
    static String t(String str) { try { MessageDigest m = MessageDigest.getInstance("MD5"); m.update(str.getBytes());
        byte[] d = m.digest(); StringBuffer sb = new StringBuffer(); for (int i = 0; i < d.length; i++) { int x = d[i]; if (x < 0) x += 256; if (x < 16) sb.append("0"); sb.append(Integer.toHexString(x)); } return sb.toString(); } catch (Exception e) { return ""; } }
    static String c(String... a) { ArrayList<String> l = new ArrayList<>(Arrays.asList(a)); Collections.sort(l); StringBuilder sb = new StringBuilder(); for (String s : l) sb.append(s); return sb.toString(); }
    // r5.h.k / l   (zc = zc.a.b(app) = devid)
    static String k(String seed, String ts, String zc, String token, String secret, String qid) {
        String strT = t(zc); String strT2 = t(String.valueOf(ts));
        return (token == null || token.isEmpty()) ? t(c(seed, t(strT.substring(9, 25)), strT2)) : t(c(seed, token, secret, t(qid), strT2)); }
    static String l(String seed, String ts, String zc, String token, String secret, String qid) {
        String strT = t(zc); String strT2 = t(String.valueOf(ts));
        return (token == null || token.isEmpty()) ? t(c(t(seed), t(strT.substring(16, 25)), strT2)).substring(9, 25) : t(c(t(seed), t(secret), t(qid), strT2)).substring(9, 25); }
    // cg.b#c (salted)
    static String ks(String seed, String ts, String zc) { return t(c(seed, t(t(zc).substring(9, 25)), t(String.valueOf(ts)), "e1da8daa1a256165e30118ea144f6795")); }
    static String ls(String seed, String ts, String zc) { return t(c(t(seed), t(t(zc).substring(16, 25)), t(String.valueOf(ts)), "e1da8daa1a256165e30118ea144f6795")).substring(9, 25); }
    static String j(String key, String iv, String plain) throws Exception { Cipher ci = Cipher.getInstance("AES/CBC/PKCS5Padding");
        ci.init(1, new SecretKeySpec(key.getBytes("utf-8"), "AES"), new IvParameterSpec(iv.getBytes())); return Base64.getEncoder().encodeToString(ci.doFinal(plain.getBytes("utf-8"))); }
    static String q(String s) { return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""; }
    public static void main(String[] a) throws Exception {
        String[][] cases = {
            {"0123456789abcdef0123456789abcdef", "1765790000123", "", "", "", "false", "device_id=86123&m2=x"},
            {"5f4dcc3b5aa765d61d8327deb882cf99", "1765790000999", "", "", "", "true", "country_code=%2B33&purpose=reset"},
            {"a3f1c2d4e5b6978877665544332211ff", "1765791234567", "tok_ABC123", "s3cr3t", "1234567890", "false", "content=" + URLEncoder.encode("Bonjour à tous *~", "UTF-8")},
        };
        StringBuilder out = new StringBuilder("[\n");
        for (int i = 0; i < cases.length; i++) {
            String[] cs = cases[i]; String devid = t("devid-" + i); String seed = t(cs[0]); String ts = cs[1];
            boolean salted = Boolean.parseBoolean(cs[5]);
            String key = salted ? ks(seed, ts, devid) : k(seed, ts, devid, cs[2], cs[3], cs[4]);
            String iv = salted ? ls(seed, ts, devid) : l(seed, ts, devid, cs[2], cs[3], cs[4]);
            out.append(String.format("  {\"devid\":%s,\"seed\":%s,\"ts\":%s,\"token\":%s,\"secret\":%s,\"qid\":%s,\"salted\":%s,\"plain\":%s,\"key\":%s,\"iv\":%s,\"p\":%s}%s\n",
                q(devid), q(seed), q(ts), q(cs[2]), q(cs[3]), q(cs[4]), salted, q(cs[6]), q(key), q(iv), q(j(key, iv, cs[6])), i < cases.length - 1 ? "," : ""));
        }
        System.out.print(out.append("]\n"));
    }
}
