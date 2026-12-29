package net.icewing.preview;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;

/** Host JVM checks using every path selected by build.py. */
public final class SiteFilesTest {
    public static void main(String[] args) throws Exception {
        for (String invalid : new String[]{null, "file", "//other", "/../file",
                "/a/..", "/a/./b", "/a\\..\\b", "/file\0"}) {
            if (SiteFiles.path(invalid) != null) throw new AssertionError(invalid);
        }
        if (!"play/index.html".equals(SiteFiles.path("/play/"))) throw new AssertionError();
        BufferedReader files = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        String path;
        int checked = 0;
        while ((path = files.readLine()) != null) {
            if (!path.equals(SiteFiles.path("/" + path))) throw new AssertionError(path);
            String mime = SiteFiles.mime(path);
            if (path.endsWith(".bin") != mime.equals("application/octet-stream")
                    || path.endsWith(".js") != mime.equals("text/javascript")
                    || path.endsWith(".html") != mime.equals("text/html")
                    || path.endsWith(".css") != mime.equals("text/css")) {
                throw new AssertionError(path + " " + mime);
            }
            checked++;
        }
        if (checked == 0) throw new AssertionError();
        System.out.println("Checked Android asset routes and MIME types for " + checked + " files.");
    }
}
