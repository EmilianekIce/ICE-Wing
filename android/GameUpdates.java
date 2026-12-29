package net.icewing.preview;

import android.app.AlertDialog;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.provider.Settings;
import android.widget.Toast;

import java.io.IOException;
import java.lang.ref.WeakReference;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.function.IntConsumer;

/** Voluntary in-app updates for the standalone release. All UI state lives on the main thread. */
final class GameUpdates {
    private final GameActivity app;
    private final UpdateFiles files;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Runnable pending;
    private AlertDialog dialog;
    private Future<?> job;
    private int session = -1;
    private long nextCheck;

    GameUpdates(GameActivity app) {
        this.app = app;
        files = new UpdateFiles(app);
    }

    void onMenu() {
        // Back backgrounds the activity, so a later visit need not recreate it.
        if (pending == null && session < 0 && (job == null || job.isDone())
                && (dialog == null || !dialog.isShowing())
                && SystemClock.elapsedRealtime() >= nextCheck) pending = this::check;
        if (pending == null) return;
        app.atLauncher(() -> {
            Runnable action = pending;
            pending = null;
            if (action != null && !worker.isShutdown()) action.run();
        });
    }

    private void whenReady(Runnable action) {
        pending = action;
        onMenu();
    }

    private void check() {
        nextCheck = SystemClock.elapsedRealtime() + 6 * 60 * 60 * 1000L;
        job = worker.submit(() -> {
            try {
                Update update = files.check();
                if (update == null) return;
                boolean ready = files.cached(update);
                app.runOnUiThread(() -> whenReady(() -> offer(update, ready)));
            } catch (Exception offline) {
                // Checking for a release never blocks offline play or requires dismissing an error.
                app.runOnUiThread(() -> nextCheck = SystemClock.elapsedRealtime() + 60000L);
            }
        });
    }

    private void offer(Update update, boolean ready) {
        AlertDialog.Builder prompt = new AlertDialog.Builder(app)
                .setTitle("ICE-Wing " + update.version)
                .setNegativeButton("Later", null);
        if (!ready) {
            long mb = (update.size + 999999) / 1000000;
            prompt.setMessage("Download this update from GitHub (" + mb + " MB)? "
                    + "You can keep playing. Android will ask before installing.")
                    .setPositiveButton("Download", (d, b) -> transfer(update, false));
        } else if (canInstall()) {
            prompt.setMessage("Update verified. Android will ask you to confirm installation. "
                    + "This will close the game.")
                    .setPositiveButton("Install", (d, b) -> transfer(update, true));
        } else {
            prompt.setMessage("Update verified. Android requires permission to install apps from "
                    + "ICE-Wing. You can turn it off again after updating.")
                    .setPositiveButton("Settings", (d, b) -> settings(update));
        }
        dialog = prompt.show();
    }

    private boolean canInstall() {
        try {
            return app.getPackageManager().canRequestPackageInstalls();
        } catch (SecurityException unavailable) {
            return false;
        }
    }

    private void settings(Update update) {
        try {
            app.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                    Uri.parse("package:" + Update.PACKAGE)));
            // The player can refuse. Even after granting permission require a new Install tap.
            pending = () -> {
                if (canInstall()) offer(update, true);
                else notice("Installation is not allowed. Your current game is unchanged.");
            };
        } catch (RuntimeException unavailable) {
            notice("This device does not allow installation from ICE-Wing.");
        }
    }

    private void transfer(Update update, boolean installing) {
        String title = installing ? "Preparing installation" : "Downloading update";
        AlertDialog.Builder builder = new AlertDialog.Builder(app)
                .setTitle("ICE-Wing " + update.version)
                .setMessage(title + "…")
                .setCancelable(false)
                .setNegativeButton("Cancel", (d, b) -> cancel());
        if (!installing) builder.setPositiveButton("Keep playing", null);
        AlertDialog progress = builder.show();
        dialog = progress;
        IntConsumer report = amount -> app.runOnUiThread(() -> {
            if (progress.isShowing()) progress.setMessage(amount == 100
                    ? "Verifying update…" : title + " · " + amount + "%");
        });
        job = worker.submit(() -> {
            try {
                if (installing) {
                    int id = files.stage(update, report);
                    app.runOnUiThread(() -> {
                        if (dialog != progress) {
                            abandon(id);
                            return;
                        }
                        session = id;
                        whenReady(() -> commit(id));
                    });
                } else {
                    files.download(update, report);
                    app.runOnUiThread(() -> {
                        if (dialog != progress) return;
                        progress.dismiss();
                        whenReady(() -> offer(update, true));
                    });
                }
            } catch (IOException | RuntimeException failed) {
                app.runOnUiThread(() -> {
                    if (dialog != progress) return;
                    progress.dismiss();
                    whenReady(() -> notice(installing
                            ? "Unable to prepare the update. Check free space and permission."
                            : "Download or verification failed. Check your connection and free space."));
                });
            }
        });
    }

    private PackageInstaller installer() {
        return app.getPackageManager().getPackageInstaller();
    }

    private void commit(int id) {
        if (session != id) return;
        try (PackageInstaller.Session install = installer().openSession(id)) {
            if (!canInstall()) throw new SecurityException();
            // Android fills in the status extras. Never expose a mutable implicit intent.
            Intent target = new Intent(app, Status.class);
            int flags = Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
            PendingIntent reply = PendingIntent.getBroadcast(app, id, target,
                    flags | PendingIntent.FLAG_CANCEL_CURRENT);
            Status.owner = new WeakReference<>(this);
            dialog.setMessage("Waiting for Android…");
            install.commit(reply.getIntentSender());
        } catch (IOException | RuntimeException unavailable) {
            cancel();
            notice("Android could not start the installer.");
        }
    }

    /** Only the system installer receives a capability to send this non-exported broadcast. */
    public static final class Status extends BroadcastReceiver {
        private static WeakReference<GameUpdates> owner = new WeakReference<>(null);

        @Override public void onReceive(Context context, Intent intent) {
            GameUpdates current = owner.get();
            int id = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1);
            if (current != null && id >= 0 && current.session == id) current.status(intent);
        }
    }

    @SuppressWarnings("deprecation") // Intent.getParcelableExtra(String, Class) requires API 33.
    private void status(Intent response) {
        int status = response.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            Intent confirmation = response.getParcelableExtra(Intent.EXTRA_INTENT);
            whenReady(() -> {
                try {
                    if (confirmation == null) throw new SecurityException();
                    app.startActivity(confirmation);
                    dialog.dismiss();
                } catch (RuntimeException unavailable) {
                    cancel();
                    notice("Android could not open the confirmation screen.");
                }
            });
        } else {
            session = -1;
            dialog.dismiss();
            pending = null;
            if (status != PackageInstaller.STATUS_SUCCESS
                    && status != PackageInstaller.STATUS_FAILURE_ABORTED) {
                whenReady(() -> notice("Android did not install the update."));
            }
        }
    }

    private void notice(String text) {
        Toast.makeText(app, text, Toast.LENGTH_LONG).show();
    }

    private void abandon(int id) {
        try {
            installer().abandonSession(id);
        } catch (RuntimeException finished) {
            // Android may already have removed the session.
        }
    }

    private void cancel() {
        pending = null;
        if (dialog != null) dialog.dismiss();
        dialog = null;
        if (job != null) job.cancel(true);
        if (session >= 0) abandon(session);
        session = -1;
    }

    void close() {
        cancel();
        worker.shutdownNow();
    }
}
