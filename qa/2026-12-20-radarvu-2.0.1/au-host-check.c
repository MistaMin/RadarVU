// Audio Unit host check for the shipped RadarVU.component: loads the component the
// AudioComponentRegistrar resolves for aufx/RdVU/OpGr, initializes it, lists and sets
// parameters, renders one second of a stereo 1 kHz sine and compares input and output.
#include <AudioToolbox/AudioToolbox.h>
#include <AudioUnit/AudioUnit.h>
#include <mach-o/dyld.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define SR 48000.0
#define FRAMES 512
#define CALLS 94  // 94 * 512 = 48128 frames, one second
#define TOTAL (FRAMES * CALLS)

static float g_in[2][FRAMES];
static float g_gen[2][TOTAL];
static long g_pos;  // samples generated so far

static OSStatus input_cb(void *ref, AudioUnitRenderActionFlags *flags,
                         const AudioTimeStamp *ts, UInt32 bus, UInt32 frames,
                         AudioBufferList *io) {
    (void)ref; (void)flags; (void)ts; (void)bus;
    for (UInt32 c = 0; c < io->mNumberBuffers; c++) {
        float *p = io->mBuffers[c].mData;
        if (!p) { p = g_in[c]; io->mBuffers[c].mData = p; }
        for (UInt32 i = 0; i < frames; i++) {
            long k = g_pos + (long)i;
            float v = (float)(0.25 * sin(2.0 * M_PI * 1000.0 * (double)k / SR));
            p[i] = v;
            if (k < TOTAL) g_gen[c][k] = v;
        }
        io->mBuffers[c].mDataByteSize = frames * sizeof(float);
    }
    g_pos += frames;
    return noErr;
}

int main(void) {
    AudioComponentDescription desc = { kAudioUnitType_Effect, 0x52645655 /* RdVU */, 0x4f704772 /* OpGr */, 0, 0 };
    AudioComponent comp = AudioComponentFindNext(NULL, &desc);
    if (!comp) { fprintf(stderr, "component not found\n"); return 2; }
    UInt32 version = 0;
    AudioComponentGetVersion(comp, &version);
    CFStringRef cname = NULL;
    AudioComponentCopyName(comp, &cname);
    char namebuf[256] = "";
    if (cname) CFStringGetCString(cname, namebuf, sizeof(namebuf), kCFStringEncodingUTF8);
    printf("component: %s version 0x%x (%u.%u.%u)\n", namebuf, version,
           (version >> 16) & 0xffff, (version >> 8) & 0xff, version & 0xff);

    AudioUnit unit = NULL;
    OSStatus st = AudioComponentInstanceNew(comp, &unit);
    printf("instantiate status %d\n", (int)st);
    if (st != noErr) return 1;

    AudioStreamBasicDescription fmt;
    memset(&fmt, 0, sizeof(fmt));
    fmt.mSampleRate = SR;
    fmt.mFormatID = kAudioFormatLinearPCM;
    fmt.mFormatFlags = kAudioFormatFlagsNativeFloatPacked | kAudioFormatFlagIsNonInterleaved;
    fmt.mFramesPerPacket = 1;
    fmt.mBytesPerFrame = 4;
    fmt.mBytesPerPacket = 4;
    fmt.mChannelsPerFrame = 2;
    fmt.mBitsPerChannel = 32;
    st = AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &fmt, sizeof(fmt));
    printf("set input format status %d\n", (int)st);
    st = AudioUnitSetProperty(unit, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 0, &fmt, sizeof(fmt));
    printf("set output format status %d\n", (int)st);
    AURenderCallbackStruct cb = { input_cb, NULL };
    st = AudioUnitSetProperty(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb, sizeof(cb));
    printf("set render callback status %d\n", (int)st);

    st = AudioUnitInitialize(unit);
    printf("initialize status %d\n", (int)st);
    if (st != noErr) return 1;

    UInt32 psize = 0;
    st = AudioUnitGetPropertyInfo(unit, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, &psize, NULL);
    UInt32 n = psize / sizeof(AudioUnitParameterID);
    printf("parameter count %u\n", n);
    AudioUnitParameterID ids[32];
    if (n > 32) n = 32;
    AudioUnitGetProperty(unit, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, ids, &psize);
    for (UInt32 i = 0; i < n; i++) {
        AudioUnitParameterInfo info;
        UInt32 isz = sizeof(info);
        memset(&info, 0, sizeof(info));
        AudioUnitGetProperty(unit, kAudioUnitProperty_ParameterInfo, kAudioUnitScope_Global, ids[i], &info, &isz);
        AudioUnitParameterValue v = 0;
        AudioUnitGetParameter(unit, ids[i], kAudioUnitScope_Global, 0, &v);
        printf("param %2u id %10u  %-32s  min %g max %g default %g current %g\n",
               i, (unsigned)ids[i], info.name, info.minValue, info.maxValue, info.defaultValue, v);
    }
    // change Display mode (id 3357091) and read it back
    AudioUnitParameterValue set = 1.0f, got = 0;
    st = AudioUnitSetParameter(unit, 3357091, kAudioUnitScope_Global, 0, set, 0);
    AudioUnitGetParameter(unit, 3357091, kAudioUnitScope_Global, 0, &got);
    printf("set Display mode -> 1: status %d, read back %g\n", (int)st, got);
    AudioUnitSetParameter(unit, 3357091, kAudioUnitScope_Global, 0, 0.0f, 0);

    static float out[2][TOTAL];
    double peak = 0, sumsq = 0;
    long finite_ok = 1, total = 0;
    for (long call = 0; call < CALLS; call++) {
        AudioTimeStamp ts;
        memset(&ts, 0, sizeof(ts));
        ts.mSampleTime = (double)(call * FRAMES);
        ts.mFlags = kAudioTimeStampSampleTimeValid;
        AudioBufferList outbl;
        outbl.mNumberBuffers = 2;
        for (int c = 0; c < 2; c++) {
            outbl.mBuffers[c].mNumberChannels = 1;
            outbl.mBuffers[c].mDataByteSize = FRAMES * sizeof(float);
            outbl.mBuffers[c].mData = &out[c][call * FRAMES];
        }
        AudioUnitRenderActionFlags flags = 0;
        st = AudioUnitRender(unit, &flags, &ts, 0, FRAMES, &outbl);
        if (st != noErr) { printf("render status %d at call %ld\n", (int)st, call); return 1; }
        for (int c = 0; c < 2; c++)
            for (int i = 0; i < FRAMES; i++) {
                float y = out[c][call * FRAMES + i];
                if (!isfinite(y)) finite_ok = 0;
                double a = fabs((double)y);
                if (a > peak) peak = a;
                sumsq += (double)y * (double)y;
                total++;
            }
    }
    printf("rendered %ld frames, finite %s, peak %.4f (%.2f dBFS), rms %.4f (%.2f dBFS)\n",
           total, finite_ok ? "yes" : "NO", peak, 20.0 * log10(peak),
           sqrt(sumsq / total), 20.0 * log10(sqrt(sumsq / total)));

    // compare with the generated input, allowing for a shift between input and output
    double best = 1e9;
    long best_shift = 0, overlap = 0;
    for (long shift = 0; shift <= 4096; shift++) {
        double md = 0;
        long cnt = 0;
        for (long k = 0; k + shift < TOTAL; k += 7) {  // sample step for speed
            for (int c = 0; c < 2; c++) {
                double d = fabs((double)out[c][k + shift] - (double)g_gen[c][k]);
                if (d > md) md = d;
                cnt++;
            }
            if (md > best) break;
        }
        if (md < best) { best = md; best_shift = shift; overlap = cnt; }
    }
    printf("input generated %ld frames; best alignment shift %ld, max |output - input| = %.3g (measured over %ld samples, step 7)\n",
           g_pos, best_shift, best, overlap);

    st = AudioUnitUninitialize(unit);
    printf("uninitialize status %d\n", (int)st);
    AudioComponentInstanceDispose(unit);

    uint32_t nimg = _dyld_image_count();
    for (uint32_t i = 0; i < nimg; i++) {
        const char *p = _dyld_get_image_name(i);
        if (p && strstr(p, "RadarVU.component"))
            printf("loaded image: %s\n", p);
    }
    return (version == 0x00020001 && finite_ok && peak > 0.2 && best < 1e-6) ? 0 : 1;
}
