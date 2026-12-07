package io.github.niiihuel.surco;

import android.app.PendingIntent;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.Settings;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

/**
 * Installs a downloaded release over the running app through the system's PackageInstaller
 * session, as Android's guide for app stores and self-updating apps describes.
 */
public final class SurcoUpdater {
    /** The system is installing it; it may still ask the user to confirm. */
    public static final int STARTED = 0;
    /** Installing apps from Surco is not allowed yet: its settings page was opened. */
    public static final int NEEDS_PERMISSION = 1;
    /**
     * The package is signed with another key than the installed app, so Android refuses it as an
     * update: it was copied to Downloads and the uninstall prompt opened, after which the copy
     * installs as a new app.
     */
    public static final int OTHER_KEY = 2;

    static final String STATUS = "io.github.niiihuel.surco.INSTALL_STATUS";
    static final String APK_NAME = "Surco.apk";

    private SurcoUpdater() {}

    public static int install(Context context, String path) throws IOException {
        File apk = new File(path);
        PackageManager manager = context.getPackageManager();
        String self = context.getPackageName();
        PackageInfo archive = manager.getPackageArchiveInfo(path, signingFlags());
        if (archive == null) {
            throw new IOException("The downloaded package is damaged");
        }
        if (!self.equals(archive.packageName)) {
            throw new IOException("The package is not Surco");
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !manager.canRequestPackageInstalls()) {
            Intent allow = new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + self))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            context.startActivity(allow);
            return NEEDS_PERMISSION;
        }
        PackageInfo installed;
        try {
            installed = manager.getPackageInfo(self, signingFlags());
        } catch (PackageManager.NameNotFoundException impossible) {
            throw new IOException(impossible);
        }
        if (!signers(archive).equals(signers(installed))) {
            replaceByHand(context, apk);
            return OTHER_KEY;
        }

        PackageInstaller installer = manager.getPackageInstaller();
        PackageInstaller.SessionParams params =
            new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(self);
        params.setSize(apk.length());
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            // An app updating itself may skip the confirmation where the system allows it.
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
        }
        int id = installer.createSession(params);
        try (PackageInstaller.Session session = installer.openSession(id)) {
            try (InputStream in = new FileInputStream(apk);
                 OutputStream out = session.openWrite("base.apk", 0, apk.length())) {
                byte[] buffer = new byte[1 << 16];
                for (int read; (read = in.read(buffer)) != -1; ) {
                    out.write(buffer, 0, read);
                }
                session.fsync(out);
            }
            Intent status = new Intent(context, SurcoInstallReceiver.class).setAction(STATUS);
            // The installer fills the result in, so the intent must stay mutable (API 31+).
            int flags = PendingIntent.FLAG_UPDATE_CURRENT
                | (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ? PendingIntent.FLAG_MUTABLE : 0);
            PendingIntent receiver = PendingIntent.getBroadcast(context, id, status, flags);
            session.commit(receiver.getIntentSender());
        } catch (IOException | RuntimeException failed) {
            installer.abandonSession(id);
            throw failed;
        }
        return STARTED;
    }

    /**
     * Android never lets one key's app update another's, nor an app reinstall itself after its
     * own removal: the new package waits in Downloads and the system's uninstall prompt opens.
     */
    static void replaceByHand(Context context, File apk) throws IOException {
        keepInDownloads(context, apk);
        Intent remove = new Intent(Intent.ACTION_DELETE, Uri.parse("package:" + context.getPackageName()))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        context.startActivity(remove);
    }

    private static void keepInDownloads(Context context, File apk) throws IOException {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ContentValues values = new ContentValues();
            values.put(MediaStore.MediaColumns.DISPLAY_NAME, APK_NAME);
            values.put(MediaStore.MediaColumns.MIME_TYPE, "application/vnd.android.package-archive");
            values.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS);
            Uri uri = context.getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
            if (uri == null) {
                throw new IOException("Downloads is not available");
            }
            try (InputStream in = new FileInputStream(apk);
                 OutputStream out = context.getContentResolver().openOutputStream(uri)) {
                if (out == null) {
                    throw new IOException("Downloads is not writable");
                }
                byte[] buffer = new byte[1 << 16];
                for (int read; (read = in.read(buffer)) != -1; ) {
                    out.write(buffer, 0, read);
                }
            }
        } else {
            // shortcut: before Android 10 the copy stays in the app's own external files, which
            // file managers show under Android/data; ask for storage access if that matters.
            File dir = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS);
            if (dir == null) {
                throw new IOException("Downloads is not available");
            }
            try (InputStream in = new FileInputStream(apk);
                 OutputStream out = new java.io.FileOutputStream(new File(dir, APK_NAME))) {
                byte[] buffer = new byte[1 << 16];
                for (int read; (read = in.read(buffer)) != -1; ) {
                    out.write(buffer, 0, read);
                }
            }
        }
    }

    @SuppressWarnings("deprecation")
    private static int signingFlags() {
        return Build.VERSION.SDK_INT >= Build.VERSION_CODES.P
            ? PackageManager.GET_SIGNING_CERTIFICATES
            : PackageManager.GET_SIGNATURES;
    }

    @SuppressWarnings("deprecation")
    private static Set<String> signers(PackageInfo info) {
        Signature[] signatures;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            signatures = info.signingInfo == null ? null : info.signingInfo.getApkContentsSigners();
        } else {
            signatures = info.signatures;
        }
        Set<String> set = new HashSet<>();
        if (signatures != null) {
            for (Signature signature : signatures) {
                set.add(Arrays.toString(signature.toByteArray()));
            }
        }
        return set;
    }
}
