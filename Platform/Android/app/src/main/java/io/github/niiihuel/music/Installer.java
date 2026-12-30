package io.github.niiihuel.music;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.os.Build;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

/** Hands a later version of the app to the phone, which only takes it with the same key, and hears what came of it. */
public final class Installer extends BroadcastReceiver {
    /** What the phone asks before it installs, until the app is in front: from behind, Android opens nothing. */
    private static Intent question;

    static void install(Context context, String file) {
        // Copying it takes longer than a frame.
        new Thread(() -> {
            try {
                hand(context, Paths.get(file));
            } catch (IOException | RuntimeException error) {
                fail(String.valueOf(error.getMessage()));
            }
        }).start();
    }

    private static void hand(Context context, Path file) throws IOException {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams wanted = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        wanted.setAppPackageName(context.getPackageName());
        if (Build.VERSION.SDK_INT >= 31) wanted.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        try (PackageInstaller.Session session = installer.openSession(installer.createSession(wanted))) {
            try (OutputStream out = session.openWrite("Surco", 0, Files.size(file))) {
                Files.copy(file, out);
                session.fsync(out);
            }
            // The phone writes in it how it went.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            session.commit(PendingIntent.getBroadcast(context, 0, new Intent(context, Installer.class), flags).getIntentSender());
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onReceive(Context context, Intent result) {
        int status = result.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
            question = result.getParcelableExtra(Intent.EXTRA_INTENT);
            if (Native.activity != null && Native.activity.isInFront()) ask(Native.activity);
        } else if (status == PackageInstaller.STATUS_FAILURE_ABORTED) {
            // Somebody said no, there or in Play Protect.
            fail("");
        } else if (status != PackageInstaller.STATUS_SUCCESS) {
            fail(String.valueOf(result.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)));
        }
    }

    static void ask(Activity activity) {
        if (question == null) return;
        Intent asked = question;
        question = null;
        activity.startActivity(asked);
    }

    private static void fail(String reason) {
        Native.MAIN.post(() -> {
            if (Native.activity == null) return;
            Native.notInstalled(Native.utf8(reason));
            Native.activity.draw();
        });
    }
}
