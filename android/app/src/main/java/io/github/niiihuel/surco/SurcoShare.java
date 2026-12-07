package io.github.niiihuel.surco;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;

import androidx.core.content.FileProvider;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;

/** Gives the selected share target temporary read access to a Replay image. */
public final class SurcoShare {
    private SurcoShare() {}

    public static void replay(Activity activity, byte[] png) throws IOException {
        File directory = new File(activity.getCacheDir(), "replay");
        if (!directory.isDirectory() && !directory.mkdirs() && !directory.isDirectory()) {
            throw new IOException("Cannot create Replay cache");
        }
        File[] stale = directory.listFiles(file ->
            file.getName().startsWith("surco-replay-")
                && file.lastModified() < System.currentTimeMillis() - 86_400_000L);
        if (stale != null) {
            for (File file : stale) {
                file.delete();
            }
        }
        File file = File.createTempFile("surco-replay-", ".png", directory);
        try (FileOutputStream stream = new FileOutputStream(file)) {
            stream.write(png);
        }
        Uri uri = FileProvider.getUriForFile(activity, activity.getPackageName() + ".gpui.fileprovider", file);
        Intent share = new Intent(Intent.ACTION_SEND)
            .setType("image/png")
            .putExtra(Intent.EXTRA_STREAM, uri)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        share.setClipData(ClipData.newRawUri("Surco Replay", uri));
        activity.runOnUiThread(() -> {
            if (!activity.isFinishing()) {
                activity.startActivity(Intent.createChooser(share, null));
            }
        });
    }
}
