package net.icewing.preview;

import java.io.IOException;
import java.io.InputStream;
import java.io.InterruptedIOException;
import java.io.OutputStream;
import java.net.URI;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.function.IntConsumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Release policy shared by Android and host JVM tests. Never follow a URL from release JSON. */
final class Update {
    static final String PACKAGE = "net.icewing.game";
    private static final String REPO = "EmilianekIce/ICE-Wing/releases/";
    static final String LATEST = "https://api.github.com/repos/" + REPO + "latest";
    private static final Pattern TAG =
            Pattern.compile("v(0|[1-9][0-9]{0,3})\\.(0|[1-9][0-9]?)\\.(0|[1-9][0-9]?)");

    final String version, url;
    final long code, size;
    private final String digest;

    private Update(String version, long code, long size, String digest) {
        this.version = version;
        this.code = code;
        this.size = size;
        this.digest = digest;
        url = "https://github.com/" + REPO + "download/v" + version + "/ICE-Wing-"
                + version + "-android.apk";
    }

    static Update asset(long installed, String tag, String name, long size, String digest) {
        Matcher parts = TAG.matcher(tag);
        if (!parts.matches() || size < 1 || size > 1024L * 1024 * 1024
                || !digest.matches("sha256:[0-9a-f]{64}")) return null;
        long code = Long.parseLong(parts.group(1)) * 1000000
                + Long.parseLong(parts.group(2)) * 10000 + Long.parseLong(parts.group(3)) * 100;
        String version = tag.substring(1);
        if (code <= installed || code > 2100000000L
                || !name.equals("ICE-Wing-" + version + "-android.apk")) return null;
        return new Update(version, code, size, digest);
    }

    static boolean assetRedirect(String location) {
        if (location == null) return false;
        try {
            URI uri = URI.create(location);
            return "https".equals(uri.getScheme()) && uri.getRawFragment() == null
                    && ("release-assets.githubusercontent.com".equals(uri.getRawAuthority())
                    || "objects.githubusercontent.com".equals(uri.getRawAuthority()));
        } catch (IllegalArgumentException invalid) {
            return false;
        }
    }

    boolean matches(long installed, byte[] signer, String app, String name, long apkCode,
                    byte[] apkSigner) {
        return PACKAGE.equals(app) && version.equals(name) && code == apkCode && code > installed
                && signer != null && signer.length != 0 && apkSigner != null
                && MessageDigest.isEqual(signer, apkSigner);
    }

    // Bound the actual stream regardless of Content-Length. Verify the bytes again
    // when staging the cached APK for installation, before committing the session.
    void transfer(InputStream input, OutputStream output, IntConsumer progress) throws IOException {
        MessageDigest sha;
        try {
            sha = MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException unavailable) {
            throw new IOException(unavailable);
        }
        byte[] buffer = new byte[128 * 1024];
        long total = 0;
        int last = -1;
        for (int n; (n = input.read(buffer)) != -1; ) {
            if (Thread.currentThread().isInterrupted()) throw new InterruptedIOException();
            total += n;
            if (total > size) throw new IOException("Oversized APK");
            sha.update(buffer, 0, n);
            if (output != null) output.write(buffer, 0, n);
            int amount = (int) (total * 100 / size);
            if (progress != null && last != amount) progress.accept(amount);
            last = amount;
        }
        StringBuilder hash = new StringBuilder("sha256:");
        for (byte b : sha.digest()) hash.append(Integer.toHexString((b & 255) + 256).substring(1));
        if (total != size || !digest.contentEquals(hash)) throw new IOException("Incorrect APK");
    }
}
