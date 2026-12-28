package tinydroid;

import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.hardware.ICameraService;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraMetadata;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.CaptureResult;
import android.hardware.camera2.ICameraDeviceCallbacks;
import android.hardware.camera2.ICameraDeviceUser;
import android.hardware.camera2.ICameraOfflineSession;
import android.hardware.camera2.impl.CameraMetadataNative;
import android.hardware.camera2.impl.CaptureResultExtras;
import android.hardware.camera2.impl.PhysicalCaptureResultInfo;
import android.hardware.camera2.params.InputConfiguration;
import android.hardware.camera2.params.OutputConfiguration;
import android.hardware.camera2.params.SessionConfiguration;
import android.hardware.camera2.utils.SubmitInfo;
import android.os.RemoteException;
import android.os.ServiceSpecificException;
import android.util.Range;
import android.view.Surface;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;

/** One open virtual camera: its streams, requests and the results that go back to Camera2. */
final class CamSession extends ICameraDeviceUser.Stub {
    private static final class St {
        final Surface surface; final int nativeId;
        St(Surface s, int n) { surface = s; nativeId = n; }
    }
    private static final class JobInfo { final int request, subseq; JobInfo(int r, int s) { request = r; subseq = s; } }

    private final Cam service;
    private final ICameraDeviceCallbacks cb;
    private final int[] dims;
    private final Rect active;
    private final HashMap<Integer, St> streams = new HashMap<>();
    private final IdentityHashMap<Surface, Integer> bySurface = new IdentityHashMap<>();
    private final HashMap<Integer, JobInfo> jobs = new HashMap<>();
    private int nextStream = 1, nextRequest = 1;
    private int repeatRequest = -1;
    private int[] repeatJobs = new int[0];
    private boolean closed, configured;

    CamSession(Cam service, ICameraDeviceCallbacks cb) {
        this.service = service;
        this.cb = cb;
        int[] i = Cam.info();
        this.dims = new int[] { i[2], i[3], Math.max(1, Math.min(60, i[4])) };
        this.active = new Rect(0, 0, dims[0], dims[1]);
        Cam.bind(this);
    }

    private static ServiceSpecificException err(int code, String s) { return new ServiceSpecificException(code, s); }
    private void check() { if (closed) throw err(ICameraService.ERROR_DISCONNECTED, "The camera has been closed"); }

    @Override public void disconnect() {
        if (closed) return;
        closed = true;
        Cam.cancel();
        for (int j : jobs.keySet()) Cam.unjob(j);
        jobs.clear();
        for (St s : streams.values()) Cam.unstream(s.nativeId);
        streams.clear();
        bySurface.clear();
        repeatJobs = new int[0];
        repeatRequest = -1;
        Cam.reset();
        service.closed(this);
    }

    @Override public int createStream(OutputConfiguration c) {
        check();
        List<Surface> l = c.getSurfaces();
        if (l == null || l.isEmpty()) throw new IllegalArgumentException("Deferred output configurations are not supported");
        Surface s = l.get(0);
        if (s == null || !s.isValid()) throw new IllegalArgumentException("The output surface is not valid");
        int n = Cam.stream(s);
        if (n <= 0) throw new IllegalArgumentException("This output surface cannot be used by the camera");
        int id = nextStream++;
        streams.put(id, new St(s, n));
        bySurface.put(s, id);
        return id;
    }
    @Override public void deleteStream(int streamId) {
        check();
        St s = streams.remove(streamId);
        if (s == null) throw new IllegalArgumentException("Unknown stream " + streamId);
        bySurface.remove(s.surface);
        Cam.unstream(s.nativeId);
        // requests that name a stream that is gone cannot run any more
        ArrayList<Integer> dead = new ArrayList<>();
        for (HashMap.Entry<Integer, JobInfo> e : jobs.entrySet()) { Cam.unjob(e.getKey()); dead.add(e.getKey()); }
        for (int j : dead) jobs.remove(j);
    }
    @Override public int createInputStream(int width, int height, int format) { throw new IllegalArgumentException("Reprocessing is not supported"); }
    @Override public Surface getInputSurface() { throw new IllegalArgumentException("Reprocessing is not supported"); }
    @Override public void beginConfigure() { check(); }
    @Override public int[] endConfigure(int operatingMode, CameraMetadataNative sessionParams) {
        check();
        if (operatingMode != NORMAL_MODE) throw new IllegalArgumentException("High-speed sessions are not supported");
        configured = true;
        return new int[0];
    }
    @Override public boolean isSessionConfigurationSupported(SessionConfiguration c) {
        if (c == null || c.getSessionType() == SessionConfiguration.SESSION_HIGH_SPEED) return false;
        if (c.getInputConfiguration() != null) return false;
        List<OutputConfiguration> l = c.getOutputConfigurations();
        if (l == null || l.isEmpty()) return false;
        for (OutputConfiguration o : l) { if (o.isDeferredConfiguration() || o.getSurfaces() == null || o.getSurfaces().size() != 1) return false; }
        return true;
    }
    @Override public void finalizeOutputConfigurations(int streamId, OutputConfiguration c) { throw new IllegalArgumentException("Deferred output configurations are not supported"); }
    @Override public void updateOutputConfiguration(int streamId, OutputConfiguration c) { check(); }
    @Override public void prepare(int streamId) { check(); }
    @Override public void prepare2(int maxCount, int streamId) { check(); }
    @Override public void tearDown(int streamId) { check(); }
    @Override public void setCameraAudioRestriction(int mode) { }
    @Override public int getGlobalAudioRestriction() { return AUDIO_RESTRICTION_NONE; }
    @Override public ICameraOfflineSession switchToOffline(ICameraDeviceCallbacks callbacks, int[] streams) { throw new IllegalArgumentException("Offline sessions are not supported"); }

    @Override public CameraMetadataNative getCameraInfo() { check(); return service.getCameraCharacteristics("0"); }

    @Override public CameraMetadataNative createDefaultRequest(int template) {
        check();
        CameraMetadataNative m = new CameraMetadataNative();
        int intent = CameraMetadata.CONTROL_CAPTURE_INTENT_PREVIEW;
        if (template == TEMPLATE_STILL_CAPTURE) intent = CameraMetadata.CONTROL_CAPTURE_INTENT_STILL_CAPTURE;
        else if (template == TEMPLATE_RECORD) intent = CameraMetadata.CONTROL_CAPTURE_INTENT_VIDEO_RECORD;
        else if (template == TEMPLATE_VIDEO_SNAPSHOT) intent = CameraMetadata.CONTROL_CAPTURE_INTENT_VIDEO_SNAPSHOT;
        else if (template == TEMPLATE_ZERO_SHUTTER_LAG) intent = CameraMetadata.CONTROL_CAPTURE_INTENT_ZERO_SHUTTER_LAG;
        else if (template == TEMPLATE_MANUAL) intent = CameraMetadata.CONTROL_CAPTURE_INTENT_MANUAL;
        m.set(CaptureRequest.CONTROL_MODE, CameraMetadata.CONTROL_MODE_AUTO);
        m.set(CaptureRequest.CONTROL_CAPTURE_INTENT, intent);
        m.set(CaptureRequest.CONTROL_AE_MODE, CameraMetadata.CONTROL_AE_MODE_ON);
        m.set(CaptureRequest.CONTROL_AE_LOCK, false);
        m.set(CaptureRequest.CONTROL_AE_EXPOSURE_COMPENSATION, 0);
        m.set(CaptureRequest.CONTROL_AE_ANTIBANDING_MODE, CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_OFF);
        m.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, new Range<>(Math.min(15, dims[2]), dims[2]));
        m.set(CaptureRequest.CONTROL_AE_PRECAPTURE_TRIGGER, CameraMetadata.CONTROL_AE_PRECAPTURE_TRIGGER_IDLE);
        m.set(CaptureRequest.CONTROL_AF_MODE, CameraMetadata.CONTROL_AF_MODE_OFF);
        m.set(CaptureRequest.CONTROL_AF_TRIGGER, CameraMetadata.CONTROL_AF_TRIGGER_IDLE);
        m.set(CaptureRequest.CONTROL_AWB_MODE, CameraMetadata.CONTROL_AWB_MODE_AUTO);
        m.set(CaptureRequest.CONTROL_AWB_LOCK, false);
        m.set(CaptureRequest.CONTROL_SCENE_MODE, CameraMetadata.CONTROL_SCENE_MODE_DISABLED);
        m.set(CaptureRequest.CONTROL_ENABLE_ZSL, false);
        m.set(CaptureRequest.FLASH_MODE, CameraMetadata.FLASH_MODE_OFF);
        m.set(CaptureRequest.LENS_OPTICAL_STABILIZATION_MODE, CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_OFF);
        m.set(CaptureRequest.NOISE_REDUCTION_MODE, CameraMetadata.NOISE_REDUCTION_MODE_OFF);
        m.set(CaptureRequest.EDGE_MODE, CameraMetadata.EDGE_MODE_OFF);
        m.set(CaptureRequest.TONEMAP_MODE, CameraMetadata.TONEMAP_MODE_FAST);
        m.set(CaptureRequest.STATISTICS_FACE_DETECT_MODE, CameraMetadata.STATISTICS_FACE_DETECT_MODE_OFF);
        m.set(CaptureRequest.SCALER_CROP_REGION, new Rect(active));
        m.set(CaptureRequest.JPEG_QUALITY, (byte) 95);
        m.set(CaptureRequest.JPEG_ORIENTATION, 0);
        m.set(CaptureRequest.SENSOR_SENSITIVITY, 100);
        return m;
    }

    private int[] targetStreams(CaptureRequest r) {
        try {
            Field f = CaptureRequest.class.getDeclaredField("mStreamIdxArray");
            f.setAccessible(true);
            int[] a = (int[]) f.get(r);
            if (a != null && a.length > 0) return a;
        } catch (Throwable e) { }
        try {
            Collection<Surface> ts = r.getTargets();
            int[] a = new int[ts.size()];
            int i = 0;
            for (Surface s : ts) {
                Integer id = bySurface.get(s);
                if (id == null) throw new IllegalArgumentException("CaptureRequest contains an unconfigured Surface");
                a[i++] = id;
            }
            if (a.length > 0) return a;
        } catch (IllegalArgumentException e) { throw e; }
        catch (Throwable e) { }
        throw new IllegalArgumentException("CaptureRequest contains an unconfigured Surface");
    }

    private static final class Built { int[] ids; int fps; int quality; }
    private Built build(CaptureRequest r, int fallbackFps) {
        check();
        if (!configured) throw new IllegalStateException("The camera is not configured");
        int[] ids = targetStreams(r);
        for (int id : ids) if (!streams.containsKey(id)) throw new IllegalArgumentException("CaptureRequest contains an unconfigured stream " + id);
        Built b = new Built();
        b.ids = ids;
        b.fps = fallbackFps;
        try {
            Range<Integer> range = r.get(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE);
            if (range != null && range.getUpper() != null && range.getUpper() > 0) b.fps = Math.max(1, Math.min(60, range.getUpper()));
        } catch (Throwable e) { }
        b.quality = 95;
        try { Byte q = r.get(CaptureRequest.JPEG_QUALITY); if (q != null) b.quality = q & 0xff; } catch (Throwable e) { }
        return b;
    }

    @Override public SubmitInfo submitRequest(CaptureRequest request, boolean streaming) {
        return submitRequestList(new CaptureRequest[] { request }, streaming);
    }

    @Override public synchronized SubmitInfo submitRequestList(CaptureRequest[] list, boolean streaming) {
        check();
        if (!configured) throw new IllegalStateException("The camera is not configured");
        if (list == null || list.length == 0) throw new IllegalArgumentException("At least one request is needed");
        int n = list.length;
        int[] js = new int[n];
        for (int i = 0; i < n; i++) {
            if (list[i] == null) throw new IllegalArgumentException("A request is null");
            Built b = build(list[i], dims[2]);
            int job = Cam.job(b.ids, b.quality);
            if (job <= 0) throw new IllegalArgumentException("A request needs an output stream");
            js[i] = job;
        }
        if (streaming) {
            if (repeatRequest >= 0) {
                Cam.cancel();
                for (int j : repeatJobs) { Cam.unjob(j); jobs.remove(j); }
            }
            int rid = nextRequest++;
            int[] sub = new int[n];
            for (int i = 0; i < n; i++) { sub[i] = i; jobs.put(js[i], new JobInfo(rid, i)); }
            Built b = build(list[n - 1], dims[2]);
            // every request in a repeating burst has its own fps range in principle; use the first
            int fps = dims[2];
            try { Range<Integer> range = list[0].get(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE); if (range != null && range.getUpper() != null) fps = range.getUpper(); } catch (Throwable e) { }
            Cam.repeat(js, sub, rid, Math.max(1, Math.min(60, fps)));
            repeatRequest = rid;
            repeatJobs = js;
            return new SubmitInfo(rid, -1);
        }
        int rid = nextRequest++;
        long last = -1;
        for (int i = 0; i < n; i++) {
            jobs.put(js[i], new JobInfo(rid, i));
            last = Cam.submit(js[i], rid, i);
        }
        return new SubmitInfo(rid, last);
    }

    @Override public synchronized long cancelRequest(int requestId) {
        check();
        if (repeatRequest == requestId) {
            long last = Cam.cancel();
            for (int j : repeatJobs) { Cam.unjob(j); jobs.remove(j); }
            repeatJobs = new int[0];
            repeatRequest = -1;
            return last;
        }
        return NO_IN_FLIGHT_REPEATING_FRAMES;
    }

    @Override public synchronized void waitUntilIdle() {
        check();
        Cam.drain();
    }
    @Override public synchronized long flush() {
        check();
        long last = Cam.flush();
        for (int j : repeatJobs) { Cam.unjob(j); jobs.remove(j); }
        repeatJobs = new int[0];
        repeatRequest = -1;
        return last;
    }

    /** Called by the camera engine (core/src/fw/camera), through the main looper. */
    public void frameDone(int requestId, int subseq, long frameNumber, long timestamp) {
        if (closed) return;
        try {
            CaptureResultExtras extras = new CaptureResultExtras(requestId, subseq, 0, 0, frameNumber, 1, 0, null, frameNumber - 1, -1, -1);
            cb.onCaptureStarted(extras, timestamp);
            CameraMetadataNative r = new CameraMetadataNative();
            r.set(CaptureResult.SENSOR_TIMESTAMP, timestamp);
            r.set(CaptureResult.REQUEST_FRAME_COUNT, (int) frameNumber);
            r.set(CaptureResult.SENSOR_ROLLING_SHUTTER_SKEW, 0L);
            r.set(CaptureResult.CONTROL_AE_STATE, CameraMetadata.CONTROL_AE_STATE_CONVERGED);
            r.set(CaptureResult.CONTROL_AF_STATE, CameraMetadata.CONTROL_AF_STATE_INACTIVE);
            r.set(CaptureResult.CONTROL_AWB_STATE, CameraMetadata.CONTROL_AWB_STATE_CONVERGED);
            r.set(CaptureResult.LENS_STATE, CameraMetadata.LENS_STATE_STATIONARY);
            r.set(CaptureResult.FLASH_STATE, CameraMetadata.FLASH_STATE_UNAVAILABLE);
            r.set(CaptureResult.STATISTICS_SCENE_FLICKER, CameraMetadata.STATISTICS_SCENE_FLICKER_NONE);
            r.set(CaptureResult.SCALER_CROP_REGION, new Rect(active));
            cb.onResultReceived(r, extras, new PhysicalCaptureResultInfo[0]);
        } catch (RemoteException e) {
            android.util.Log.w("tinydroid", "camera result", e);
        } catch (RuntimeException e) {
            android.util.Log.w("tinydroid", "camera result", e);
        }
    }
}
