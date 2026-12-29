package net.icewing.preview;

import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.util.function.IntConsumer;
import javax.net.ssl.HttpsURLConnection;

/** Worker thread only. The WebView and public storage never see the downloaded APK. */
final class UpdateFiles {
    private final PackageManager packages;
    private final File cache, apk;

    UpdateFiles(Context app) {
        packages = app.getPackageManager();
        cache = app.getCacheDir();
        apk = new File(cache, "icewing-update.apk");
    }

    private static HttpsURLConnection get(String url, boolean asset) throws IOException {
        for (int i = 0; i < 4; i++) {
            HttpsURLConnection request = (HttpsURLConnection) new URL(url).openConnection();
            request.setInstanceFollowRedirects(false);
            request.setUseCaches(false);
            request.setConnectTimeout(10000);
            request.setReadTimeout(20000);
            request.setRequestProperty("User-Agent", "ICE-Wing");
            request.setRequestProperty("Accept-Encoding", "identity");
            request.setRequestProperty("Accept", asset ? "application/octet-stream"
                    : "application/vnd.github+json");
            try {
                int status = request.getResponseCode();
                if (status == 200) return request;
                url = request.getHeaderField("Location");
                if (!asset || (status != 301 && status != 302 && status != 303
                        && status != 307 && status != 308) || !Update.assetRedirect(url)) {
                    throw new IOException("Unexpected GitHub response");
                }
            } catch (IOException | RuntimeException error) {
                request.disconnect();
                throw error;
            }
            request.disconnect();
        }
        throw new IOException("Too many redirects");
    }

    private static JSONObject latest() throws IOException, JSONException {
        HttpsURLConnection request = get(Update.LATEST, false);
        try (InputStream input = request.getInputStream()) {
            ByteArrayOutputStream json = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = input.read(buffer)) != -1; ) {
                if (json.size() + n > 1024 * 1024) throw new IOException("Oversized metadata");
                json.write(buffer, 0, n);
            }
            return new JSONObject(json.toString("UTF-8"));
        } finally {
            request.disconnect();
        }
    }

    Update check() throws IOException, JSONException {
        // A killed process may leave a large partial transfer behind. It must
        // neither consume space indefinitely nor be mistaken for an update.
        File[] leftovers = cache.listFiles((dir, name) ->
                name.startsWith("icewing-download-") && name.endsWith(".apk"));
        if (leftovers != null) for (File partial : leftovers) partial.delete();
        long installed = installed().getLongVersionCode();
        JSONObject release = latest();
        if (release.getBoolean("draft") || release.getBoolean("prerelease")) return null;
        String tag = release.getString("tag_name");
        JSONArray files = release.getJSONArray("assets");
        for (int i = 0; i < files.length(); i++) {
            JSONObject item = files.getJSONObject(i);
            if (!"uploaded".equals(item.optString("state"))) continue;
            Update update = Update.asset(installed, tag, item.optString("name"),
                    item.optLong("size"), item.optString("digest"));
            if (update != null) return update;
        }
        apk.delete();
        return null;
    }

    @SuppressWarnings("deprecation") // int flags are supported on Android 11 and 12.
    private PackageInfo installed() throws IOException {
        try {
            return packages.getPackageInfo(Update.PACKAGE, PackageManager.GET_SIGNING_CERTIFICATES);
        } catch (PackageManager.NameNotFoundException missing) {
            throw new IOException(missing);
        }
    }

    private static byte[] signer(PackageInfo info) {
        if (info.signingInfo == null || info.signingInfo.hasMultipleSigners()) return null;
        // Compare only the current signer. No rotation or historical certificates.
        Signature[] certificates = info.signingInfo.getApkContentsSigners();
        return certificates != null && certificates.length == 1
                ? certificates[0].toByteArray() : null;
    }

    @SuppressWarnings("deprecation")
    private void verify(Update update, File file) throws IOException {
        PackageInfo running = installed();
        PackageInfo next = packages.getPackageArchiveInfo(file.getPath(),
                PackageManager.GET_SIGNING_CERTIFICATES);
        if (next == null || next.applicationInfo == null
                || next.applicationInfo.minSdkVersion > Build.VERSION.SDK_INT
                || (next.applicationInfo.flags & (ApplicationInfo.FLAG_DEBUGGABLE
                        | ApplicationInfo.FLAG_TEST_ONLY)) != 0
                || !update.matches(running.getLongVersionCode(), signer(running), next.packageName,
                        next.versionName, next.getLongVersionCode(), signer(next))) {
            throw new IOException("APK identity or compatibility check failed");
        }
    }

    boolean cached(Update update) {
        if (!apk.isFile()) return false;
        try (InputStream input = new FileInputStream(apk)) {
            update.transfer(input, null, null);
            verify(update, apk);
            return true;
        } catch (IOException | RuntimeException invalid) {
            apk.delete();
            return false;
        }
    }

    void download(Update update, IntConsumer progress) throws IOException {
        // Need both the private cache and Android's staging area during installation.
        if (cache.getUsableSpace() < 2 * update.size) throw new IOException("Not enough space");
        File part = File.createTempFile("icewing-download-", ".apk", cache);
        try {
            HttpsURLConnection request = get(update.url, true);
            try (InputStream input = request.getInputStream();
                 OutputStream output = new FileOutputStream(part)) {
                update.transfer(input, output, progress);
            } finally {
                request.disconnect();
            }
            verify(update, part);
            if (!part.renameTo(apk)) throw new IOException("Cannot cache update");
        } finally {
            part.delete();
        }
    }

    int stage(Update update, IntConsumer progress) throws IOException {
        verify(update, apk);
        PackageInstaller installer = packages.getPackageInstaller();
        PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(
                PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(Update.PACKAGE);
        params.setSize(update.size);
        if (Build.VERSION.SDK_INT >= 31) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
        }
        if (Build.VERSION.SDK_INT >= 33) {
            params.setPackageSource(PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE);
        }
        int id = installer.createSession(params);
        try (PackageInstaller.Session session = installer.openSession(id);
             InputStream input = new FileInputStream(apk);
             OutputStream output = session.openWrite("base.apk", 0, update.size)) {
            update.transfer(input, output, progress);
            session.fsync(output);
            return id;
        } catch (IOException | RuntimeException invalid) {
            installer.abandonSession(id);
            throw invalid;
        }
    }
}
