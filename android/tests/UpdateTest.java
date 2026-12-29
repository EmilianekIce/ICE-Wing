package net.icewing.preview;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InterruptedIOException;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;

/** Offline host JVM tests. No keys, devices, network or package installer required. */
public final class UpdateTest {
    private static final String APK = "ICE-Wing-0.8.5-android.apk";
    private static final String HASH =
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    private static void check(boolean ok) {
        if (!ok) throw new AssertionError();
    }

    private static ByteArrayInputStream bytes(String value) {
        return new ByteArrayInputStream(value.getBytes(StandardCharsets.US_ASCII));
    }

    private static void reject(Update update, String body) throws IOException {
        ByteArrayOutputStream written = new ByteArrayOutputStream();
        try {
            update.transfer(bytes(body), written, null);
            throw new AssertionError(body);
        } catch (IOException expected) {
            check(written.size() <= update.size);
        }
    }

    public static void main(String[] args) throws IOException {
        Update update = Update.asset(80400, "v0.8.5", APK, 3, HASH);
        check(update != null && update.code == 80500 && "0.8.5".equals(update.version));
        check(update.url.equals("https://github.com/EmilianekIce/ICE-Wing/releases/download/v0.8.5/" + APK));
        check(Update.asset(80500, "v0.8.5", APK, 3, HASH) == null);
        check(Update.asset(80600, "v0.8.5", APK, 3, HASH) == null);
        for (String version : new String[]{"", "0.8", "0.8.5-beta", "0.08.5", "0.8.100",
                "0.100.5", "2100.0.1", "99999999999.0.0", "0.8.5/other", "0.8.5\n"}) {
            check(Update.asset(0, "v" + version, "ICE-Wing-" + version + "-android.apk", 3, HASH) == null);
        }
        check(Update.asset(0, "v1.23.45", "ICE-Wing-1.23.45-android.apk", 3, HASH).code == 1234500);
        for (String invalid : new String[]{"../" + APK, "ICE-Wing-v0.8.5-android.apk", APK + ".zip"}) {
            check(Update.asset(80400, "v0.8.5", invalid, 3, HASH) == null);
        }
        check(Update.asset(80400, "v0.8.5", APK, 3, "") == null);
        check(Update.asset(80400, "v0.8.5", APK, 3, HASH + "0") == null);
        check(Update.asset(80400, "v0.8.5", APK, 0, HASH) == null);
        check(Update.asset(80400, "v0.8.5", APK, Long.MAX_VALUE, HASH) == null);
        check(Update.assetRedirect("https://release-assets.githubusercontent.com/download?sig=example"));
        check(Update.assetRedirect("https://objects.githubusercontent.com/download"));
        for (String invalid : new String[]{null, "/other", "https://[", "http://objects.githubusercontent.com/",
                "https://objects.githubusercontent.com:8080/", "https://objects.githubusercontent.com@other.net/",
                "https://objects.githubusercontent.com.other.net/", "https://other.net/#objects.githubusercontent.com"}) {
            check(!Update.assetRedirect(invalid));
        }

        byte[] current = { 1, 2 }, next = current.clone();
        check(update.matches(80400, current, Update.PACKAGE, "0.8.5", 80500, next));
        check(!update.matches(80400, current, "net.icewing.preview", "0.8.5", 80500, next));
        check(!update.matches(80400, current, Update.PACKAGE, "0.8.6", 80500, next));
        check(!update.matches(80400, current, Update.PACKAGE, "0.8.5", 80501, next));
        check(!update.matches(80500, current, Update.PACKAGE, "0.8.5", 80500, next));
        for (byte[] invalid : new byte[][]{null, {}, { 1 }, { 1, 3 }}) {
            check(!update.matches(80400, current, Update.PACKAGE, "0.8.5", 80500, invalid));
            check(!update.matches(80400, invalid, Update.PACKAGE, "0.8.5", 80500, next));
        }
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        int[] progress = {-1};
        update.transfer(bytes("abc"), output, percent -> progress[0] = percent);
        check(progress[0] == 100 && Arrays.equals(output.toByteArray(), new byte[]{97, 98, 99}));
        update.transfer(bytes("abc"), null, null);
        reject(update, "ab");
        reject(update, "abd");
        reject(update, "abcd");
        Thread.currentThread().interrupt();
        try {
            update.transfer(bytes("abc"), null, null);
            throw new AssertionError("Cancellation ignored");
        } catch (InterruptedIOException expected) {
            Thread.interrupted();
        }
        System.out.println("Android update policy, installer identity and byte stream checks passed.");
    }
}
