package net.icewing.preview;

/** Translate a decoded URL path to a file in the APK public assets directory. */
final class SiteFiles {
    static String path(String path) {
        if (path == null || !path.startsWith("/") || path.contains("\\")
                || path.contains("\0") || path.contains("//")) return null;
        if (path.equals("/play/")) return "play/index.html";
        for (String part : path.split("/")) {
            if (part.equals(".") || part.equals("..")) return null;
        }
        return path.substring(1);
    }

    static String mime(String path) {
        switch (path.substring(path.lastIndexOf('.') + 1)) {
            case "html": return "text/html";
            case "js": return "text/javascript";
            case "css": return "text/css";
            case "woff2": return "font/woff2";
            case "svg": return "image/svg+xml";
            case "png": return "image/png";
            case "jpg": return "image/jpeg";
            case "webp": return "image/webp";
            case "glb": return "model/gltf-binary";
            case "json": return "application/json";
            case "NOTICE":
            case "LICENSE":
            case "md":
            case "txt": return "text/plain";
            default: return "application/octet-stream";
        }
    }
}
