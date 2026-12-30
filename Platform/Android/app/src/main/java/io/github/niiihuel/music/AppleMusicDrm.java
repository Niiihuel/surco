package io.github.niiihuel.music;

import android.media.AudioFormat;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCrypto;
import android.media.MediaDrm;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import android.os.Build;
import android.util.Log;

import java.io.File;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.HashMap;
import java.util.UUID;

/**
 * Apple Music Widevine AAC via the phone's own Widevine L3 CDM (MediaDrm) and MediaCodec.
 *
 * Keys never reach Java or Rust: MediaDrm keeps the session keys and MediaCrypto/MediaCodec decrypts
 * samples inside its pipeline. We feed fMP4 samples with CryptoInfo from Rust and encode decoded PCM
 * back to AAC-LC into an unencrypted .m4a that downloads.rs tags and keeps.
 */
public final class AppleMusicDrm {
    private static final String TAG = "SurcoDrm";
    private static final UUID WIDEVINE_UUID = UUID.fromString("edef8ba9-79d6-4ace-a3c8-27dcd51d21ed");

    private static MediaDrm drm;
    private static byte[] sessionId;
    private static TrackTrack active;

    private AppleMusicDrm() {}

    /** Opens (or reopens) an L3 session and returns the Widevine license challenge bytes. */
    static byte[] openSession(byte[] psshBox) throws Exception {
        if (drm == null) {
            drm = new MediaDrm(WIDEVINE_UUID);
            if (Build.VERSION.SDK_INT < 35) {
                tryForceL3(drm);
            }
        }
        if (sessionId != null) {
            try {
                drm.closeSession(sessionId);
            } catch (Exception ignored) {}
            sessionId = null;
        }
        byte[] sid = openL3Session(drm);
        sessionId = sid;
        HashMap<String, String> params = new HashMap<>();
        MediaDrm.KeyRequest request = drm.getKeyRequest(sid, psshBox, "audio/mp4", MediaDrm.KEY_TYPE_STREAMING, params);
        byte[] challenge = request.getData();
        if (challenge == null || challenge.length == 0) throw new IllegalStateException("MediaDrm returned an empty license challenge");
        Log.i(TAG, "Widevine session level=" + drm.getPropertyString("securityLevel") + " challenge=" + challenge.length + "B");
        return challenge;
    }

    private static void tryForceL3(MediaDrm d) {
        try {
            if (!"L3".equals(d.getPropertyString("securityLevel"))) {
                d.setPropertyString("securityLevel", "L3");
            }
        } catch (IllegalArgumentException | IllegalStateException error) {
            Log.w(TAG, "securityLevel L3 property not accepted: " + error.getMessage());
        }
    }

    private static byte[] openL3Session(MediaDrm d) throws Exception {
        for (int attempt = 0; attempt < 2; attempt++) {
            try {
                if (Build.VERSION.SDK_INT >= 35) {
                    try {
                        return d.openSession(MediaDrm.SECURITY_LEVEL_SW_SECURE_CRYPTO);
                    } catch (IllegalArgumentException unsupported) {
                        Log.w(TAG, "openSession(SW_SECURE_CRYPTO) unsupported, trying default session: " + unsupported.getMessage());
                    }
                }
                tryForceL3(d);
                return d.openSession();
            } catch (android.media.NotProvisionedException notProvisioned) {
                Log.w(TAG, "Widevine not provisioned; provisioning now");
                if (attempt == 1) throw notProvisioned;
                provision(d);
            }
        }
        throw new IllegalStateException("unreachable provisioning state");
    }

    private static void provision(MediaDrm d) throws Exception {
        MediaDrm.ProvisionRequest req = d.getProvisionRequest();
        String url = req.getDefaultUrl();
        byte[] body = req.getData();
        java.net.HttpURLConnection conn = (java.net.HttpURLConnection) new java.net.URL(url).openConnection();
        conn.setRequestMethod("POST");
        conn.setDoOutput(true);
        conn.setConnectTimeout(20000);
        conn.setReadTimeout(20000);
        conn.setRequestProperty("Content-Type", "application/json");
        String b64 = new String(body, "UTF-8").trim();
        if (!b64.matches("[A-Za-z0-9+/=_-]+")) {
            b64 = android.util.Base64.encodeToString(body, android.util.Base64.NO_WRAP);
        }
        byte[] postBody = ("{\"signedRequest\":\"" + b64 + "\"}").getBytes("UTF-8");
        try (java.io.OutputStream out = conn.getOutputStream()) {
            out.write(postBody);
        }
        int code = conn.getResponseCode();
        java.io.ByteArrayOutputStream buf = new java.io.ByteArrayOutputStream();
        try (java.io.InputStream in = code >= 400 ? conn.getErrorStream() : conn.getInputStream()) {
            byte[] tmp = new byte[4096];
            int n;
            while (in != null && (n = in.read(tmp)) != -1) buf.write(tmp, 0, n);
        }
        conn.disconnect();
        byte[] resp = buf.toByteArray();
        Log.i(TAG, "Widevine provisioning HTTP " + code + " resp=" + resp.length + "B url=" + url);
        if (code < 200 || code >= 300 || resp.length == 0) {
            throw new IllegalStateException("Widevine provisioning failed HTTP " + code + " body=" + new String(resp, "UTF-8"));
        }
        d.provideProvisionResponse(resp);
        Log.i(TAG, "provision response JSON accepted by CDM (" + resp.length + "B)");
    }

    static void provideLicense(byte[] license) throws Exception {
        if (drm == null || sessionId == null) throw new IllegalStateException("no open Widevine session");
        if (license == null || license.length == 0) throw new IllegalArgumentException("empty license bytes");
        drm.provideKeyResponse(sessionId, license);
        Log.i(TAG, "license accepted by MediaDrm (" + license.length + "B)");
    }

    private static final class TrackTrack {
        MediaCodec decoder;
        MediaCodec encoder;
        MediaCrypto crypto;
        MediaMuxer muxer;
        String outPath;
        boolean cryptoUsed;
        boolean muxerStarted;
        int muxTrackIndex = -1;
        boolean encoderConfigured;
        boolean decoderEosReceived;
        boolean encoderEosSent;
        boolean encoderEosReceived;
        int heldDecoderIndex = -1;
        int heldCopied;
        final MediaCodec.BufferInfo heldInfo = new MediaCodec.BufferInfo();
        int decoderSampleRate;
        int decoderChannels;
        final MediaCodec.CryptoInfo cryptoInfo = new MediaCodec.CryptoInfo();
        final MediaCodec.BufferInfo outInfo = new MediaCodec.BufferInfo();
        final MediaCodec.BufferInfo encInfo = new MediaCodec.BufferInfo();
    }

    static void beginTrack(String outPath, int sampleRate, int channels, byte[] csd) throws Exception {
        beginInternal(outPath, sampleRate, channels, csd, true);
    }

    private static void beginInternal(String outPath, int sampleRate, int channels, byte[] csd, boolean withCrypto) throws Exception {
        abortTrack();
        TrackTrack t = new TrackTrack();
        try {
            t.outPath = outPath;
            t.cryptoUsed = withCrypto;
            File file = new File(outPath);
            if (file.exists() && !file.delete()) Log.w(TAG, "could not delete previous temp output");
            t.muxer = new MediaMuxer(outPath, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);

            MediaFormat format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, sampleRate, channels);
            if (csd != null && csd.length > 0) format.setByteBuffer("csd-0", ByteBuffer.wrap(csd));
            format.setInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT);
            format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 65536);

            if (withCrypto) {
                if (sessionId == null) throw new IllegalStateException("no licensed Widevine session");
                t.crypto = new MediaCrypto(WIDEVINE_UUID, sessionId);
                if (t.crypto.requiresSecureDecoderComponent(MediaFormat.MIMETYPE_AUDIO_AAC)) {
                    Log.w(TAG, "MediaCrypto says audio/mp4a-latm wants a secure decoder");
                }
                t.decoder = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_AAC);
                t.decoder.configure(format, null, t.crypto, 0);
            } else {
                t.decoder = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_AAC);
                t.decoder.configure(format, null, null, 0);
            }
            t.decoder.start();
            active = t;
        } catch (Exception error) {
            cleanup(t);
            throw error;
        }
    }

    /** Feeds `count` packed samples; on the last batch with isLast=true, signals EOS on the final sample. */
    static void pushBatch(byte[] packed, int count, boolean isLast) throws Exception {
        TrackTrack t = active;
        if (t == null) throw new IllegalStateException("no active transcode track");
        ByteBuffer buf = ByteBuffer.wrap(packed).order(ByteOrder.LITTLE_ENDIAN);
        for (int i = 0; i < count; i++) {
            if (buf.remaining() < 4 + 16 + 16 + 8 + 4 + 4 + 4 + 4) throw new IllegalArgumentException("packed sample header short");
            int sampleLen = buf.getInt();
            byte[] iv = new byte[16];
            byte[] kid = new byte[16];
            buf.get(iv);
            buf.get(kid);
            long pts = buf.getLong();
            int mode = buf.getInt();
            int cryptBlocks = buf.getInt();
            int skipBlocks = buf.getInt();
            int subsCount = buf.getInt();
            int[] clear = new int[subsCount];
            int[] enc = new int[subsCount];
            for (int s = 0; s < subsCount; s++) {
                clear[s] = buf.getInt();
                enc[s] = buf.getInt();
            }
            if (sampleLen < 0 || buf.remaining() < sampleLen) throw new IllegalArgumentException("packed sample body short");

            int inIndex = -1;
            long deadline = System.nanoTime() + 20_000_000_000L;
            while (inIndex < 0) {
                inIndex = t.decoder.dequeueInputBuffer(10_000);
                if (inIndex >= 0) break;
                pump(t, 0);
                if (System.nanoTime() > deadline) throw new IllegalStateException("decoder input timed out");
            }
            ByteBuffer input = t.decoder.getInputBuffer(inIndex);
            if (input == null) throw new IllegalStateException("decoder input buffer is null");
            input.clear();
            buf.position(buf.position());
            if (input.capacity() < sampleLen) throw new IllegalArgumentException("sample larger than codec input buffer");
            byte[] body = new byte[sampleLen];
            buf.get(body);
            input.put(body);

            int flags = (isLast && i == count - 1) ? MediaCodec.BUFFER_FLAG_END_OF_STREAM : 0;
            if (t.cryptoUsed) {
                t.cryptoInfo.set(subsCount, clear, enc, kid, iv, mode);
                if (cryptBlocks > 0 || skipBlocks > 0) {
                    t.cryptoInfo.setPattern(new MediaCodec.CryptoInfo.Pattern(cryptBlocks, skipBlocks));
                }
                t.decoder.queueSecureInputBuffer(inIndex, 0, t.cryptoInfo, pts, flags);
            } else {
                t.decoder.queueInputBuffer(inIndex, 0, sampleLen, pts, flags);
            }
        }
        for (int drain = 0; drain < 64; drain++) {
            boolean moved = pump(t, 0);
            if (!moved) break;
        }
    }

    private static void ensureEncoder(TrackTrack t) throws Exception {
        if (t.encoderConfigured) return;
        MediaFormat encFormat = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, t.decoderSampleRate, t.decoderChannels);
        encFormat.setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC);
        encFormat.setInteger(MediaFormat.KEY_BIT_RATE, 256000);
        encFormat.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, 65536);
        t.encoder = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_AAC);
        t.encoder.configure(encFormat, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        t.encoder.start();
        t.encoderConfigured = true;
    }

    /** One step of the decode -> encode -> mux pipeline. Returns true if anything moved. */
    private static boolean pump(TrackTrack t, long timeoutUs) throws Exception {
        boolean progress = false;

        if (!t.encoderConfigured) {
            // Give the decoder output format a chance to arrive with the first dequeued output.
        }
        if (t.heldDecoderIndex < 0 && !t.decoderEosReceived) {
            int o = t.decoder.dequeueOutputBuffer(t.outInfo, timeoutUs);
            if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                MediaFormat out = t.decoder.getOutputFormat();
                t.decoderSampleRate = out.getInteger(MediaFormat.KEY_SAMPLE_RATE);
                t.decoderChannels = out.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
                ensureEncoder(t);
                progress = true;
            } else if (o >= 0) {
                if ((t.outInfo.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                    t.decoderEosReceived = true;
                    t.decoder.releaseOutputBuffer(o, false);
                } else if (t.outInfo.size == 0) {
                    t.decoder.releaseOutputBuffer(o, false);
                    progress = true;
                } else {
                    t.heldDecoderIndex = o;
                    t.heldCopied = 0;
                    t.heldInfo.set(t.outInfo.offset, t.outInfo.size, t.outInfo.presentationTimeUs, t.outInfo.flags);
                }
            }
        }

        if (!t.encoderConfigured && t.decoderEosReceived) {
            if (t.decoderSampleRate <= 0) t.decoderSampleRate = 48000;
            if (t.decoderChannels <= 0) t.decoderChannels = 2;
            ensureEncoder(t);
        }

        if (t.heldDecoderIndex >= 0 && t.encoderConfigured) {
            int e = t.encoder.dequeueInputBuffer(0);
            if (e >= 0) {
                ByteBuffer in = t.encoder.getInputBuffer(e);
                ByteBuffer out = t.decoder.getOutputBuffer(t.heldDecoderIndex);
                if (in == null || out == null) throw new IllegalStateException("null codec buffer");
                int remaining = t.heldInfo.size - t.heldCopied;
                in.clear();
                int toCopy = Math.min(remaining, in.capacity());
                ByteBuffer slice = out.duplicate();
                slice.position(t.heldInfo.offset + t.heldCopied);
                slice.limit(t.heldInfo.offset + t.heldCopied + toCopy);
                in.put(slice);
                t.encoder.queueInputBuffer(e, 0, toCopy, t.heldInfo.presentationTimeUs, 0);
                t.heldCopied += toCopy;
                if (t.heldCopied >= t.heldInfo.size) {
                    t.decoder.releaseOutputBuffer(t.heldDecoderIndex, false);
                    t.heldDecoderIndex = -1;
                }
                progress = true;
            }
        }

        if (t.encoderConfigured && t.decoderEosReceived && t.heldDecoderIndex < 0 && !t.encoderEosSent) {
            int e = t.encoder.dequeueInputBuffer(0);
            if (e >= 0) {
                long pts = t.heldInfo.presentationTimeUs;
                t.encoder.queueInputBuffer(e, 0, 0, pts, MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                t.encoderEosSent = true;
                progress = true;
            }
        }

        if (t.encoderConfigured) {
            int eo = t.encoder.dequeueOutputBuffer(t.encInfo, 0);
            while (true) {
                if (eo == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    if (!t.muxerStarted) {
                        t.muxTrackIndex = t.muxer.addTrack(t.encoder.getOutputFormat());
                        t.muxer.start();
                        t.muxerStarted = true;
                    }
                    progress = true;
                } else if (eo >= 0) {
                    if ((t.encInfo.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                        t.encoderEosReceived = true;
                    }
                    if (t.muxerStarted && t.encInfo.size > 0 && (t.encInfo.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0) {
                        ByteBuffer b = t.encoder.getOutputBuffer(eo);
                        if (b != null) {
                            b.position(t.encInfo.offset);
                            b.limit(t.encInfo.offset + t.encInfo.size);
                            t.muxer.writeSampleData(t.muxTrackIndex, b, t.encInfo);
                        }
                    }
                    t.encoder.releaseOutputBuffer(eo, false);
                    progress = true;
                } else {
                    break;
                }
                eo = t.encoder.dequeueOutputBuffer(t.encInfo, 0);
            }
        }
        return progress;
    }

    static void endTrack() throws Exception {
        TrackTrack t = active;
        if (t == null) throw new IllegalStateException("no active transcode track");
        long deadline = System.nanoTime() + 60_000_000_000L;
        try {
            while (!t.encoderEosReceived) {
                boolean moved = pump(t, 10_000);
                if (!moved) {
                    try { Thread.sleep(2); } catch (InterruptedException ignored) {}
                }
                if (System.nanoTime() > deadline) throw new IllegalStateException("transcode finish timed out");
            }
            if (t.muxerStarted) {
                t.muxer.stop();
            } else {
                throw new IllegalStateException("encoder produced no output format");
            }
        } finally {
            cleanup(t);
        }
    }

    static void abortTrack() {
        TrackTrack t = active;
        active = null;
        if (t != null) cleanup(t);
    }

    private static void cleanup(TrackTrack t) {
        try { if (t.decoder != null) { t.decoder.stop(); } } catch (Exception ignored) {}
        try { if (t.decoder != null) { t.decoder.release(); } } catch (Exception ignored) {}
        try { if (t.encoder != null) { t.encoder.stop(); } } catch (Exception ignored) {}
        try { if (t.encoder != null) { t.encoder.release(); } } catch (Exception ignored) {}
        try { if (t.crypto != null) { t.crypto.release(); } } catch (Exception ignored) {}
        try { if (t.muxer != null) { t.muxer.release(); } } catch (Exception ignored) {}
    }

}
