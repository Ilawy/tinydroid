package tinydroid;

import android.graphics.ImageFormat;
import android.graphics.Rect;
import android.hardware.CameraInfo;
import android.hardware.CameraStatus;
import android.hardware.ICamera;
import android.hardware.ICameraClient;
import android.hardware.ICameraService;
import android.hardware.ICameraServiceListener;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraMetadata;
import android.hardware.camera2.ICameraDeviceCallbacks;
import android.hardware.camera2.ICameraDeviceUser;
import android.hardware.camera2.impl.CameraMetadataNative;
import android.hardware.camera2.params.StreamConfiguration;
import android.hardware.camera2.params.StreamConfigurationDuration;
import android.hardware.camera2.params.VendorTagDescriptor;
import android.hardware.camera2.params.VendorTagDescriptorCache;
import android.hardware.camera2.utils.CameraIdAndSessionConfiguration;
import android.hardware.camera2.utils.ConcurrentCameraIdCombination;
import android.os.IBinder;
import android.os.RemoteException;
import android.os.ServiceSpecificException;
import android.util.Range;
import android.util.Rational;
import android.util.Size;
import android.util.SizeF;
import java.util.ArrayList;

/**
 * The camera service: one virtual camera whose sensor is a photo, a video that loops, or the
 * computer's own camera (see core/src/fw/camera). It is present only when tinydroid was started
 * with --camera; without one nothing here is advertised and apps see the same device as before.
 */
public final class Cam extends ICameraService.Stub {
    // ---- core/src/fw/camera ----
    static native int[] info();
    static native void bind(Object session);
    static native int stream(android.view.Surface s);
    static native void unstream(int id);
    static native int job(int[] streams, int quality);
    static native void unjob(int id);
    static native long submit(int job, int requestId, int subseq);
    static native void repeat(int[] jobs, int[] subseqs, int requestId, int fps);
    static native long cancel();
    static native long drain();
    static native long flush();
    static native void reset();

    private static Cam only;
    private final ArrayList<ICameraServiceListener> listeners = new ArrayList<>();
    private CamSession session;

    static Cam get() {
        if (!available()) return null;
        if (only == null) only = new Cam();
        return only;
    }
    /** Is there a camera for apps? */
    static boolean available() { return info()[0] != 0; }
    static int lens() { return info()[1]; }
    private static int[] dims() { int[] i = info(); return new int[] { i[2], i[3], i[4] }; }

    private static void bad(int code, String msg) { throw new ServiceSpecificException(code, msg); }
    private boolean ok(String id) { return id != null && id.equals("0"); }

    @Override public int getNumberOfCameras(int type) { return available() ? 1 : 0; }

    @Override public CameraInfo getCameraInfo(int cameraId) {
        if (!available() || cameraId != 0) bad(ERROR_ILLEGAL_ARGUMENT, "Unknown camera " + cameraId);
        CameraInfo ci = new CameraInfo();
        ci.info.facing = lens() == 0 ? android.hardware.Camera.CameraInfo.CAMERA_FACING_FRONT : android.hardware.Camera.CameraInfo.CAMERA_FACING_BACK;
        ci.info.orientation = 0;
        return ci;
    }

    @Override public CameraStatus[] addListener(ICameraServiceListener l) {
        if (l != null && !listeners.contains(l)) listeners.add(l);
        if (!available()) return new CameraStatus[0];
        CameraStatus s = new CameraStatus();
        s.cameraId = "0";
        s.status = ICameraServiceListener.STATUS_PRESENT;
        return new CameraStatus[] { s };
    }
    @Override public void removeListener(ICameraServiceListener l) { listeners.remove(l); }

    @Override public ICameraDeviceUser connectDevice(ICameraDeviceCallbacks callbacks, String cameraId, String opPackageName, String featureId, int clientUid) {
        if (!available() || !ok(cameraId)) bad(ERROR_ILLEGAL_ARGUMENT, "Unknown camera " + cameraId);
        if (callbacks == null) bad(ERROR_ILLEGAL_ARGUMENT, "No camera callback");
        if (session != null) bad(ERROR_CAMERA_IN_USE, "The camera is already open");
        if (opPackageName != null && !"android".equals(opPackageName) && Pm.get().perm("android.permission.CAMERA", opPackageName) != 0) bad(ERROR_PERMISSION_DENIED, "Camera permission is not granted");
        session = new CamSession(this, callbacks);
        return session;
    }
    @Override public ICamera connect(ICameraClient client, int cameraId, String opPackageName, int clientUid, int clientPid) {
        bad(ERROR_INVALID_OPERATION, "The old camera API (android.hardware.Camera) is not available");
        return null;
    }
    @Override public ICamera connectLegacy(ICameraClient client, int cameraId, int halVersion, String opPackageName, int clientUid) {
        bad(ERROR_INVALID_OPERATION, "The old camera API (android.hardware.Camera) is not available");
        return null;
    }

    void closed(CamSession s) { if (session == s) session = null; }

    @Override public boolean supportsCameraApi(String cameraId, int apiVersion) { return available() && ok(cameraId) && apiVersion == API_VERSION_2; }
    @Override public boolean isHiddenPhysicalCamera(String cameraId) { return false; }
    @Override public String getLegacyParameters(int cameraId) { bad(ERROR_INVALID_OPERATION, "Legacy parameters are not available"); return null; }
    @Override public VendorTagDescriptor getCameraVendorTagDescriptor() { return null; }
    @Override public VendorTagDescriptorCache getCameraVendorTagCache() { return null; }
    @Override public ConcurrentCameraIdCombination[] getConcurrentCameraIds() { return new ConcurrentCameraIdCombination[0]; }
    @Override public boolean isConcurrentSessionConfigurationSupported(CameraIdAndSessionConfiguration[] s) { return false; }
    @Override public void setTorchMode(String cameraId, boolean on, IBinder client) { if (on) bad(ERROR_INVALID_OPERATION, "This camera has no flash"); }
    @Override public void notifySystemEvent(int event, int[] args) { }
    @Override public void notifyDeviceStateChange(long state) { }

    @Override public CameraMetadataNative getCameraCharacteristics(String cameraId) {
        if (!available() || !ok(cameraId)) bad(ERROR_ILLEGAL_ARGUMENT, "Unknown camera " + cameraId);
        int[] d = dims();
        int w = d[0], h = d[1], fps = Math.max(1, Math.min(60, d[2]));
        int[] sizes = sizes(w, h);
        CameraMetadataNative m = new CameraMetadataNative();
        ArrayList<Integer> tags = new ArrayList<>();
        Rect active = new Rect(0, 0, w, h);
        put(m, CameraCharacteristics.LENS_FACING, lens(), tags);
        put(m, CameraCharacteristics.SENSOR_ORIENTATION, 0, tags);
        put(m, CameraCharacteristics.INFO_SUPPORTED_HARDWARE_LEVEL, CameraMetadata.INFO_SUPPORTED_HARDWARE_LEVEL_LIMITED, tags);
        put(m, CameraCharacteristics.REQUEST_AVAILABLE_CAPABILITIES, new int[] { CameraMetadata.REQUEST_AVAILABLE_CAPABILITIES_BACKWARD_COMPATIBLE }, tags);
        put(m, CameraCharacteristics.REQUEST_PARTIAL_RESULT_COUNT, 1, tags);
        put(m, CameraCharacteristics.REQUEST_MAX_NUM_OUTPUT_STREAMS, new int[] { 0, 3, 2 }, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_ACTIVE_ARRAY_SIZE, active, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_PIXEL_ARRAY_SIZE, new Size(w, h), tags);
        put(m, CameraCharacteristics.SENSOR_INFO_PHYSICAL_SIZE, new SizeF(w / 100.0f, h / 100.0f), tags);
        put(m, CameraCharacteristics.SENSOR_INFO_EXPOSURE_TIME_RANGE, new Range<>(1_000_000L, 1_000_000_000L), tags);
        put(m, CameraCharacteristics.SENSOR_INFO_MAX_FRAME_DURATION, 1_000_000_000L, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_SENSITIVITY_RANGE, new Range<>(100, 1600), tags);
        put(m, CameraCharacteristics.SENSOR_INFO_COLOR_FILTER_ARRANGEMENT, CameraMetadata.SENSOR_INFO_COLOR_FILTER_ARRANGEMENT_RGB, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_WHITE_LEVEL, 255, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE, CameraMetadata.SENSOR_INFO_TIMESTAMP_SOURCE_REALTIME, tags);
        put(m, CameraCharacteristics.SENSOR_INFO_LENS_SHADING_APPLIED, false, tags);
        put(m, CameraCharacteristics.SENSOR_MAX_ANALOG_SENSITIVITY, 1600, tags);
        put(m, CameraCharacteristics.SENSOR_REFERENCE_ILLUMINANT1, CameraMetadata.SENSOR_REFERENCE_ILLUMINANT1_DAYLIGHT, tags);
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_APERTURES, new float[] { 2.0f }, tags);
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_FILTER_DENSITIES, new float[] { 0.0f }, tags);
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_FOCAL_LENGTHS, new float[] { 4.0f }, tags);
        put(m, CameraCharacteristics.LENS_INFO_AVAILABLE_OPTICAL_STABILIZATION, new int[] { CameraMetadata.LENS_OPTICAL_STABILIZATION_MODE_OFF }, tags);
        put(m, CameraCharacteristics.LENS_INFO_MINIMUM_FOCUS_DISTANCE, 0.0f, tags);
        put(m, CameraCharacteristics.LENS_INFO_HYPERFOCAL_DISTANCE, 0.0f, tags);
        put(m, CameraCharacteristics.LENS_INFO_FOCUS_DISTANCE_CALIBRATION, CameraMetadata.LENS_INFO_FOCUS_DISTANCE_CALIBRATION_APPROXIMATE, tags);
        put(m, CameraCharacteristics.FLASH_INFO_AVAILABLE, false, tags);
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_MODES, new int[] { CameraMetadata.CONTROL_AE_MODE_ON }, tags);
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_ANTIBANDING_MODES, new int[] { CameraMetadata.CONTROL_AE_ANTIBANDING_MODE_OFF }, tags);
        put(m, CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES, new Range[] { new Range<>(Math.min(15, fps), fps) }, tags);
        put(m, CameraCharacteristics.CONTROL_AE_COMPENSATION_RANGE, new Range<>(0, 0), tags);
        put(m, CameraCharacteristics.CONTROL_AE_COMPENSATION_STEP, new Rational(1, 6), tags);
        put(m, CameraCharacteristics.CONTROL_AE_LOCK_AVAILABLE, true, tags);
        put(m, CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES, new int[] { CameraMetadata.CONTROL_AF_MODE_OFF }, tags);
        put(m, CameraCharacteristics.CONTROL_AWB_AVAILABLE_MODES, new int[] { CameraMetadata.CONTROL_AWB_MODE_AUTO }, tags);
        put(m, CameraCharacteristics.CONTROL_AWB_LOCK_AVAILABLE, true, tags);
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_MODES, new int[] { CameraMetadata.CONTROL_MODE_AUTO }, tags);
        put(m, CameraCharacteristics.CONTROL_AVAILABLE_SCENE_MODES, new int[] { CameraMetadata.CONTROL_SCENE_MODE_DISABLED }, tags);
        put(m, CameraCharacteristics.CONTROL_MAX_REGIONS, new int[] { 0, 0, 0 }, tags);
        put(m, CameraCharacteristics.EDGE_AVAILABLE_EDGE_MODES, new int[] { CameraMetadata.EDGE_MODE_OFF }, tags);
        put(m, CameraCharacteristics.NOISE_REDUCTION_AVAILABLE_NOISE_REDUCTION_MODES, new int[] { CameraMetadata.NOISE_REDUCTION_MODE_OFF }, tags);
        put(m, CameraCharacteristics.TONEMAP_AVAILABLE_TONE_MAP_MODES, new int[] { CameraMetadata.TONEMAP_MODE_FAST }, tags);
        put(m, CameraCharacteristics.TONEMAP_MAX_CURVE_POINTS, 0, tags);
        put(m, CameraCharacteristics.COLOR_CORRECTION_AVAILABLE_ABERRATION_MODES, new int[] { CameraMetadata.COLOR_CORRECTION_ABERRATION_MODE_OFF }, tags);
        put(m, CameraCharacteristics.STATISTICS_INFO_AVAILABLE_FACE_DETECT_MODES, new int[] { CameraMetadata.STATISTICS_FACE_DETECT_MODE_OFF }, tags);
        put(m, CameraCharacteristics.STATISTICS_INFO_MAX_FACE_COUNT, 0, tags);
        put(m, CameraCharacteristics.SCALER_AVAILABLE_MAX_DIGITAL_ZOOM, 1.0f, tags);
        put(m, CameraCharacteristics.SCALER_CROPPING_TYPE, CameraMetadata.SCALER_CROPPING_TYPE_CENTER_ONLY, tags);
        int[] formats = { ImageFormat.YUV_420_888, 0x21, 0x22 };
        long frame = 1_000_000_000L / fps;
        long stall = Math.max(frame, 33_000_000L);
        put(m, CameraCharacteristics.SCALER_AVAILABLE_STREAM_CONFIGURATIONS, configs(sizes, formats, false), tags);
        put(m, CameraCharacteristics.SCALER_AVAILABLE_MIN_FRAME_DURATIONS, durations(sizes, formats, frame), tags);
        put(m, CameraCharacteristics.SCALER_AVAILABLE_STALL_DURATIONS, durations(sizes, formats, stall), tags);
        put(m, CameraCharacteristics.JPEG_AVAILABLE_THUMBNAIL_SIZES, new Size[] { new Size(0, 0) }, tags);
        int t = CameraMetadataNative.getTag("android.request.availableCharacteristicsKeys"); if (t >= 0 && !tags.contains(t)) tags.add(t);
        m.set(CameraCharacteristics.REQUEST_AVAILABLE_CHARACTERISTICS_KEYS, arr(tags));
        m.set(CameraCharacteristics.REQUEST_AVAILABLE_REQUEST_KEYS, tagsOf("android.control.mode", "android.control.captureIntent", "android.control.aeMode", "android.control.aeLock", "android.control.aeExposureCompensation", "android.control.aeAntibandingMode", "android.control.aeTargetFpsRange", "android.control.aePrecaptureTrigger", "android.control.afMode", "android.control.afTrigger", "android.control.awbMode", "android.control.awbLock", "android.control.sceneMode", "android.control.enableZsl", "android.flash.mode", "android.lens.opticalStabilizationMode", "android.noiseReduction.mode", "android.edge.mode", "android.tonemap.mode", "android.statistics.faceDetectMode", "android.scaler.cropRegion", "android.jpeg.quality", "android.jpeg.orientation", "android.sensor.sensitivity"));
        m.set(CameraCharacteristics.REQUEST_AVAILABLE_RESULT_KEYS, tagsOf("android.sensor.timestamp", "android.request.frameCount", "android.sensor.rollingShutterSkew", "android.control.aeState", "android.control.afState", "android.control.awbState", "android.lens.state", "android.flash.state", "android.statistics.sceneFlicker", "android.scaler.cropRegion"));
        return m;
    }

    @SuppressWarnings({ "unchecked", "rawtypes" })
    private static void put(CameraMetadataNative m, CameraCharacteristics.Key k, Object v, ArrayList<Integer> tags) {
        m.set(k, v);
        int t = CameraMetadataNative.getTag(k.getName());
        if (t >= 0 && !tags.contains(t)) tags.add(t);
    }
    private static int[] arr(ArrayList<Integer> l) { int[] r = new int[l.size()]; for (int i = 0; i < r.length; i++) r[i] = l.get(i); return r; }
    private static int[] tagsOf(String... names) { int[] r = new int[names.length]; for (int i = 0; i < names.length; i++) r[i] = CameraMetadataNative.getTag(names[i]); return r; }

    /** Sizes of the same shape as the source, no larger than it, largest first. */
    static int[] sizes(int w, int h) {
        int lw = Math.max(w, h), lh = Math.min(w, h);
        int[] longs = { lw, 1920, 1280, 960, 800, 640, 480, 320, 160 };
        ArrayList<Integer> out = new ArrayList<>();
        for (int a : longs) {
            if (a > lw) continue;
            int b = (int) Math.round((double) a * lh / lw / 2) * 2;
            if (b < 2) b = 2;
            int ww = w >= h ? a : b, hh = w >= h ? b : a;
            if (ww > w || hh > h || ww > lw || hh > lh) continue;
            if (ww % 2 != 0) ww--;
            if (hh % 2 != 0) hh--;
            int flat = ww > hh ? ww << 16 | hh : hh << 16 | ww;
            if (!out.contains(flat)) out.add(flat);
        }
        int[] r = new int[out.size() * 2];
        for (int i = 0; i < out.size(); i++) { int f = out.get(i); r[2 * i] = f >>> 16; r[2 * i + 1] = f & 0xffff; }
        return r;
    }

    private static StreamConfiguration[] configs(int[] sizes, int[] formats, boolean input) {
        ArrayList<StreamConfiguration> l = new ArrayList<>();
        for (int f : formats) for (int i = 0; i < sizes.length; i += 2) l.add(new StreamConfiguration(f, sizes[i], sizes[i + 1], input));
        return l.toArray(new StreamConfiguration[0]);
    }
    private static StreamConfigurationDuration[] durations(int[] sizes, int[] formats, long ns) {
        ArrayList<StreamConfigurationDuration> l = new ArrayList<>();
        for (int f : formats) for (int i = 0; i < sizes.length; i += 2) l.add(new StreamConfigurationDuration(f, sizes[i], sizes[i + 1], ns));
        return l.toArray(new StreamConfigurationDuration[0]);
    }
}
