package id.tinydroid.cam;

import android.app.Activity;
import android.content.pm.PackageManager;
import android.graphics.ImageFormat;
import android.hardware.camera2.*;
import android.media.Image;
import android.media.ImageReader;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import java.nio.ByteBuffer;
import java.util.Arrays;

public final class Main extends Activity {
    static final String T = "CamTest";
    CameraManager cm;
    CameraDevice dev;
    ImageReader yuv, jpg;
    HandlerThread ht;
    Handler h;
    SurfaceView view;
    Surface preview;
    CameraCaptureSession session;
    int gotYuv, gotJpg;
    boolean configured;

    void log(String s) { Log.i(T, s); }

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        cm = (CameraManager) getSystemService(CAMERA_SERVICE);
        view = new SurfaceView(this);
        setContentView(view);
        view.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override public void surfaceCreated(SurfaceHolder sh) { preview = sh.getSurface(); log("surface " + preview); if (dev != null) configure(); }
            @Override public void surfaceChanged(SurfaceHolder sh, int f, int w, int h) { log("surface changed " + w + "x" + h); }
            @Override public void surfaceDestroyed(SurfaceHolder sh) { }
        });
        if (checkSelfPermission("android.permission.CAMERA") != PackageManager.PERMISSION_GRANTED) {
            log("asking for permission");
            requestPermissions(new String[] { "android.permission.CAMERA" }, 7);
            return;
        }
        start();
    }
    @Override public void onRequestPermissionsResult(int c, String[] p, int[] r) {
        log("permission result " + (r.length > 0 ? r[0] : -99));
        if (r.length > 0 && r[0] == PackageManager.PERMISSION_GRANTED) start(); else log("DONE denied");
    }

    void start() {
        ht = new HandlerThread("camtest"); ht.start(); h = new Handler(ht.getLooper());
        try {
            String[] ids = cm.getCameraIdList();
            log("cameras " + Arrays.toString(ids));
            if (ids.length == 0) { log("DONE none"); return; }
            String id = ids[0];
            CameraCharacteristics cc = cm.getCameraCharacteristics(id);
            log("facing " + cc.get(CameraCharacteristics.LENS_FACING) + " level " + cc.get(CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL));
            log("dims " + cc.get(CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE));
            java.util.List<CameraCharacteristics.Key<?>> keys = cc.getKeys();
            log("keys " + (keys == null ? "null" : keys.size()));
            log("request keys " + cc.getAvailableCaptureRequestKeys().size() + " result keys " + cc.getAvailableCaptureResultKeys().size());
            cm.openCamera(id, new CameraDevice.StateCallback() {
                @Override public void onOpened(CameraDevice d) { dev = d; log("opened"); h.post(() -> configure()); }
                @Override public void onDisconnected(CameraDevice d) { log("disconnected"); }
                @Override public void onError(CameraDevice d, int e) { log("open error " + e); }
            }, h);
        } catch (Throwable e) {
            log("FAIL start " + Log.getStackTraceString(e));
        }
    }

    synchronized void configure() {
        if (configured || dev == null || preview == null || !preview.isValid()) return;
        configured = true;
        try {
            yuv = ImageReader.newInstance(320, 240, ImageFormat.YUV_420_888, 3);
            jpg = ImageReader.newInstance(320, 240, ImageFormat.JPEG, 2);
            yuv.setOnImageAvailableListener(r -> {
                Image im = r.acquireNextImage();
                if (im == null) return;
                byte[] y = new byte[16];
                ByteBuffer b = im.getPlanes()[0].getBuffer();
                b.get(y);
                gotYuv++;
                log("YUV " + im.getWidth() + "x" + im.getHeight() + " fmt " + im.getFormat() + " planes " + im.getPlanes().length + " rowStride " + im.getPlanes()[0].getRowStride() + " first " + Arrays.toString(y) + " ts " + im.getTimestamp());
                im.close();
                if (gotYuv == 3) log("DONE yuv");
            }, h);
            jpg.setOnImageAvailableListener(r -> {
                Image im = r.acquireNextImage();
                if (im == null) return;
                ByteBuffer b = im.getPlanes()[0].getBuffer();
                byte[] d = new byte[b.remaining()];
                b.get(d);
                gotJpg++;
                log("JPEG " + im.getWidth() + "x" + im.getHeight() + " bytes " + d.length + " magic " + (d.length > 1 ? ((d[0] & 255) << 8 | (d[1] & 255)) : -1));
                im.close();
                log("DONE jpeg");
            }, h);
            dev.createCaptureSession(Arrays.asList(preview, yuv.getSurface(), jpg.getSurface()), new CameraCaptureSession.StateCallback() {
                @Override public void onConfigured(CameraCaptureSession s) {
                    session = s;
                    log("session configured");
                    try {
                        CaptureRequest.Builder pr = dev.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                        pr.addTarget(preview);
                        pr.addTarget(yuv.getSurface());
                        s.setRepeatingRequest(pr.build(), new CameraCaptureSession.CaptureCallback() {
                            int n;
                            @Override public void onCaptureCompleted(CameraCaptureSession ss, CaptureRequest req, TotalCaptureResult res) {
                                if (++n == 2) log("preview results " + n + " ae=" + res.get(CaptureResult.CONTROL_AE_STATE) + " ts=" + res.get(CaptureResult.SENSOR_TIMESTAMP));
                                if (n == 2) {
                                    try {
                                        CaptureRequest.Builder rb = dev.createCaptureRequest(CameraDevice.TEMPLATE_STILL_CAPTURE);
                                        rb.addTarget(jpg.getSurface());
                                        rb.set(CaptureRequest.JPEG_QUALITY, (byte) 90);
                                        s.capture(rb.build(), null, h);
                                        log("requests sent");
                                    } catch (Throwable e) { log("FAIL still " + Log.getStackTraceString(e)); }
                                }
                            }
                        }, h);
                    } catch (Throwable e) { log("FAIL req " + Log.getStackTraceString(e)); }
                }
                @Override public void onConfigureFailed(CameraCaptureSession s) { log("FAIL configure"); }
            }, h);
        } catch (Throwable e) { log("FAIL configure " + Log.getStackTraceString(e)); }
    }
}
