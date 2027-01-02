// Encode the rehearsal host's numbered frames and processed audio in isolation.
#import <AVFoundation/AVFoundation.h>
#import <ImageIO/ImageIO.h>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <vector>

[[noreturn]] static void fail(NSString *reason, NSError *error = nil) {
    fprintf(stderr, "Recording failed — %s\n", (error.localizedDescription ?: reason).UTF8String);
    exit(1);
}

static CFDictionaryRef decodeOptions() {
    static CFDictionaryRef options = (__bridge_retained CFDictionaryRef)@{
        (NSString *)kCGImageSourceShouldCache: @NO,
        (NSString *)kCGImageSourceShouldCacheImmediately: @NO
    };
    return options;
}

static NSString *drawFrame(NSURL *file, CVPixelBufferRef buffer, CGColorSpaceRef color,
                           size_t width, size_t height) {
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)file, nullptr);
    CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0, decodeOptions()) : nullptr;
    if (source) CFRelease(source);
    if (!image || CGImageGetWidth(image) != width || CGImageGetHeight(image) != height) {
        if (image) CGImageRelease(image);
        return [@"Invalid frame " stringByAppendingString:file.lastPathComponent];
    }

    if (CVPixelBufferLockBaseAddress(buffer, 0) != kCVReturnSuccess) {
        CGImageRelease(image);
        return @"Cannot lock frame";
    }
    const auto w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer);
    CGContextRef ctx = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(buffer), w, h, 8,
        CVPixelBufferGetBytesPerRow(buffer), color,
        kCGBitmapByteOrder32Little | (CGBitmapInfo)kCGImageAlphaPremultipliedFirst);
    if (!ctx) {
        CGImageRelease(image);
        CVPixelBufferUnlockBaseAddress(buffer, 0);
        return @"Frame conversion failed";
    }
    // H.264 requires even dimensions. Keep the original pixels at top left,
    // overwriting the frame with Copy and filling only odd-dimension padding strips black.
    CGContextSetBlendMode(ctx, kCGBlendModeCopy);
    if (w > width) CGContextFillRect(ctx, CGRectMake(width, 0, w - width, h));
    if (h > height) CGContextFillRect(ctx, CGRectMake(0, 0, w, h - height));
    CGContextDrawImage(ctx, CGRectMake(0, h - height, width, height), image);
    CGContextRelease(ctx);
    CGImageRelease(image);
    CVPixelBufferUnlockBaseAddress(buffer, 0);
    return nil;
}

static bool completed(dispatch_semaphore_t done) {
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) == 0;
}

struct PipelineState {
    static constexpr int kRingCapacity = 24;
    static constexpr double kStallTimeoutSeconds = 15.0;

    struct Slot {
        CVPixelBufferRef buffer = nullptr;
        bool ready = false;
    };

    std::mutex mu;
    std::condition_variable cvCanProduce;
    std::condition_variable cvCanConsume;
    std::condition_variable cvDone;
    std::vector<Slot> slots;
    int capacity = 0;
    int totalFrames = 0;
    int nextProduce = 0;
    int nextConsume = 0;
    int remainingInputs = 2;
    std::atomic<bool> aborted{false};
    std::atomic<double> lastProgress{0.0};
    NSString *errorReason = nil;
    NSError *errorObj = nil;

    explicit PipelineState(int frames)
        : slots(std::min(frames, kRingCapacity)),
          capacity(std::min(frames, kRingCapacity)),
          totalFrames(frames),
          lastProgress(NSProcessInfo.processInfo.systemUptime) {}

    ~PipelineState() {
        for (auto &slot : slots) {
            if (slot.buffer) {
                CVPixelBufferRelease(slot.buffer);
                slot.buffer = nullptr;
            }
        }
    }

    void touchProgress() {
        lastProgress.store(NSProcessInfo.processInfo.systemUptime, std::memory_order_relaxed);
    }

    void abort(NSString *reason, NSError *err = nil) {
        std::lock_guard<std::mutex> lk(mu);
        if (!aborted.load(std::memory_order_relaxed)) {
            errorReason = reason;
            errorObj = err;
            aborted.store(true, std::memory_order_release);
        }
        cvCanProduce.notify_all();
        cvCanConsume.notify_all();
        cvDone.notify_all();
    }

    void inputFinished() {
        std::lock_guard<std::mutex> lk(mu);
        if (--remainingInputs <= 0) cvDone.notify_all();
    }

    int claimNext() {
        std::unique_lock<std::mutex> lk(mu);
        cvCanProduce.wait(lk, [&] {
            return aborted.load(std::memory_order_relaxed) ||
                   nextProduce >= totalFrames ||
                   (nextProduce - nextConsume) < capacity;
        });
        if (aborted.load(std::memory_order_relaxed) || nextProduce >= totalFrames) return -1;
        return nextProduce++;
    }

    void publish(int idx, CVPixelBufferRef buffer) {
        std::lock_guard<std::mutex> lk(mu);
        if (aborted.load(std::memory_order_relaxed)) {
            CVPixelBufferRelease(buffer);
            return;
        }
        auto &slot = slots[idx % capacity];
        slot.buffer = buffer;
        slot.ready = true;
        if (idx == nextConsume) cvCanConsume.notify_one();
    }

    CVPixelBufferRef takeNext(int &outIndex, bool &timedOut) {
        timedOut = false;
        std::unique_lock<std::mutex> lk(mu);
        if (aborted.load(std::memory_order_relaxed) || nextConsume >= totalFrames) return nullptr;
        auto &slot = slots[nextConsume % capacity];
        if (!slot.ready) {
            bool ok = cvCanConsume.wait_for(lk, std::chrono::duration<double>(kStallTimeoutSeconds), [&] {
                return aborted.load(std::memory_order_relaxed) || slot.ready;
            });
            if (!ok) {
                timedOut = true;
                return nullptr;
            }
            if (aborted.load(std::memory_order_relaxed)) return nullptr;
        }
        outIndex = nextConsume++;
        CVPixelBufferRef buffer = slot.buffer;
        slot.buffer = nullptr;
        slot.ready = false;
        cvCanProduce.notify_one();
        return buffer;
    }
};

static void encode(NSURL *dir, NSURL *output, int w, int h, int fps, int count, CMTime end) {
    int width = (w + 1) & ~1, height = (h + 1) & ~1;
    NSError *error = nil;

    NSURL *audioURL = [dir URLByAppendingPathComponent:@"audio.wav"];
    auto audioAsset = [AVURLAsset URLAssetWithURL:audioURL options:nil];
    AVAssetTrack *audioTrack = [audioAsset tracksWithMediaType:AVMediaTypeAudio].firstObject;
    if (!audioTrack) fail([@"Missing track " stringByAppendingString:AVMediaTypeAudio]);

    auto audioReader = [[AVAssetReader alloc] initWithAsset:audioAsset error:&error];
    if (!audioReader) fail(@"Cannot read audio", error);
    audioReader.timeRange = CMTimeRangeMake(kCMTimeZero, CMTimeMinimum(end, audioTrack.timeRange.duration));
    auto audioOutput = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:audioTrack outputSettings:nil];
    audioOutput.alwaysCopiesSampleData = NO;
    if (![audioReader canAddOutput:audioOutput]) fail(@"Unsupported audio track");
    [audioReader addOutput:audioOutput];

    auto writer = [[AVAssetWriter alloc] initWithURL:output fileType:AVFileTypeQuickTimeMovie error:&error];
    if (!writer) fail(@"Cannot create movie", error);

    auto video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:@{
        AVVideoCodecKey: AVVideoCodecTypeH264, AVVideoWidthKey: @(width), AVVideoHeightKey: @(height),
        AVVideoCompressionPropertiesKey: @{
            AVVideoAverageBitRateKey: @(std::clamp<int64_t>(1LL*width*height*fps/3, 1000000, 40000000)),
            AVVideoAllowFrameReorderingKey: @NO
        }
    }];
    auto adapter = [AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:video
        sourcePixelBufferAttributes:@{
            (NSString *)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
            (NSString *)kCVPixelBufferWidthKey: @(width), (NSString *)kCVPixelBufferHeightKey: @(height),
            (NSString *)kCVPixelBufferIOSurfacePropertiesKey: @{}
        }];
    if (![writer canAddInput:video]) fail(@"Unsupported encoder settings");
    [writer addInput:video];

    CMFormatDescriptionRef audioFormat = (__bridge CMFormatDescriptionRef)audioTrack.formatDescriptions.firstObject;
    auto audio = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio
                                                    outputSettings:nil
                                                  sourceFormatHint:audioFormat];
    if (![writer canAddInput:audio]) fail(@"Unsupported audio settings");
    [writer addInput:audio];

    if (![audioReader startReading]) fail(@"Cannot read audio", audioReader.error);
    if (![writer startWriting]) fail(@"Encoder unavailable", writer.error);
    [writer startSessionAtSourceTime:kCMTimeZero];

    CVPixelBufferPoolRef pool = adapter.pixelBufferPool;
    if (!pool) fail(@"Missing frame pool");
    CFRetain(pool);
    CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);

    auto state = std::make_shared<PipelineState>(count);
    dispatch_group_t workerGroup = dispatch_group_create();
    dispatch_queue_t decodeQueue = dispatch_queue_create("mud.movie.decode", DISPATCH_QUEUE_CONCURRENT);
    dispatch_queue_t videoQueue = dispatch_queue_create("mud.movie.video", DISPATCH_QUEUE_SERIAL);
    dispatch_queue_t audioQueue = dispatch_queue_create("mud.movie.audio", DISPATCH_QUEUE_SERIAL);

    const int workerCount = std::min({count, state->capacity,
        std::max(1, int(NSProcessInfo.processInfo.activeProcessorCount))});
    for (int t = 0; t < workerCount; ++t) {
        dispatch_group_async(workerGroup, decodeQueue, ^{
            while (true) {
                int idx = state->claimNext();
                if (idx < 0) break;
                @autoreleasepool {
                    CVPixelBufferRef buffer = nullptr;
                    if (CVPixelBufferPoolCreatePixelBuffer(nullptr, pool, &buffer) != kCVReturnSuccess) {
                        state->abort(@"Frame allocation failed");
                        break;
                    }
                    NSURL *file = [dir URLByAppendingPathComponent:[NSString stringWithFormat:@"%06d.png", idx]];
                    if (NSString *err = drawFrame(file, buffer, color, size_t(w), size_t(h))) {
                        CVPixelBufferRelease(buffer);
                        state->abort(err);
                        break;
                    }
                    state->publish(idx, buffer);
                }
            }
        });
    }

    __block bool videoFinished = false;
    void (^finishVideo)(void) = ^{
        if (!videoFinished) {
            videoFinished = true;
            [video markAsFinished];
            state->inputFinished();
        }
    };
    [video requestMediaDataWhenReadyOnQueue:videoQueue usingBlock:^{
        if (videoFinished) return;
        while (video.readyForMoreMediaData) {
            if (state->aborted.load(std::memory_order_acquire)) {
                finishVideo();
                return;
            }
            if (writer.status != AVAssetWriterStatusWriting) {
                state->abort(@"Movie encoder stalled", writer.error);
                finishVideo();
                return;
            }
            int idx = 0;
            bool timedOut = false;
            CVPixelBufferRef buffer = state->takeNext(idx, timedOut);
            if (!buffer) {
                if (timedOut) state->abort(@"Movie encoder stalled", writer.error);
                finishVideo();
                return;
            }
            BOOL ok = [adapter appendPixelBuffer:buffer withPresentationTime:CMTimeMake(idx, fps)];
            CVPixelBufferRelease(buffer);
            if (!ok) {
                state->abort(@"Frame submission failed", writer.error);
                finishVideo();
                return;
            }
            state->touchProgress();
            if (idx + 1 == count) {
                finishVideo();
                return;
            }
        }
    }];

    __block bool audioFinished = false;
    void (^finishAudio)(void) = ^{
        if (!audioFinished) {
            audioFinished = true;
            [audio markAsFinished];
            state->inputFinished();
        }
    };
    [audio requestMediaDataWhenReadyOnQueue:audioQueue usingBlock:^{
        if (audioFinished) return;
        while (audio.readyForMoreMediaData) {
            if (state->aborted.load(std::memory_order_acquire)) {
                finishAudio();
                return;
            }
            if (writer.status != AVAssetWriterStatusWriting) {
                state->abort(@"Movie encoder stalled", writer.error);
                finishAudio();
                return;
            }
            CMSampleBufferRef sample = [audioOutput copyNextSampleBuffer];
            if (!sample) {
                if (audioReader.status == AVAssetReaderStatusFailed)
                    state->abort(@"Cannot read audio", audioReader.error);
                finishAudio();
                return;
            }
            BOOL ok = [audio appendSampleBuffer:sample];
            CFRelease(sample);
            if (!ok) {
                state->abort(@"Audio submission failed", writer.error);
                finishAudio();
                return;
            }
            state->touchProgress();
        }
    }];

    bool stalled = false;
    while (true) {
        std::unique_lock<std::mutex> lk(state->mu);
        if (state->aborted.load(std::memory_order_relaxed) || state->remainingInputs == 0) break;
        double elapsed = NSProcessInfo.processInfo.systemUptime -
                         state->lastProgress.load(std::memory_order_relaxed);
        double waitSec = PipelineState::kStallTimeoutSeconds - elapsed;
        if (waitSec <= 0.0) {
            stalled = true;
            if (!state->aborted.load(std::memory_order_relaxed)) {
                state->errorReason = @"Movie encoder stalled";
                state->errorObj = writer.error;
                state->aborted.store(true, std::memory_order_release);
            }
            state->cvCanProduce.notify_all();
            state->cvCanConsume.notify_all();
            break;
        }
        state->cvDone.wait_for(lk, std::chrono::duration<double>(std::min(waitSec, 0.5)), [&] {
            return state->aborted.load(std::memory_order_relaxed) || state->remainingInputs == 0;
        });
        if (!state->aborted.load(std::memory_order_relaxed) && state->remainingInputs > 0 &&
            writer.status != AVAssetWriterStatusWriting) {
            state->errorReason = @"Movie encoder stalled";
            state->errorObj = writer.error;
            state->aborted.store(true, std::memory_order_release);
            state->cvCanProduce.notify_all();
            state->cvCanConsume.notify_all();
            break;
        }
    }

    if (state->aborted.load(std::memory_order_acquire)) {
        if (!stalled) {
            dispatch_sync(videoQueue, ^{ videoFinished = true; });
            dispatch_sync(audioQueue, ^{ audioFinished = true; });
        }
        [audioReader cancelReading];
        [writer cancelWriting];
        dispatch_group_wait(workerGroup, DISPATCH_TIME_FOREVER);
        CGColorSpaceRelease(color);
        CFRelease(pool);
        fail(state->errorReason ?: @"Movie encoding failed", state->errorObj);
    }

    dispatch_group_wait(workerGroup, DISPATCH_TIME_FOREVER);
    CGColorSpaceRelease(color);
    CFRelease(pool);

    [writer endSessionAtSourceTime:end];
    auto done = dispatch_semaphore_create(0);
    [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
    if (!completed(done) || writer.status != AVAssetWriterStatusCompleted)
        fail(@"Movie encoding timed out", writer.error);

    auto movie = [AVURLAsset URLAssetWithURL:output options:nil];
    for (AVMediaType type in @[AVMediaTypeVideo, AVMediaTypeAudio]) {
        AVAssetTrack *track = [movie tracksWithMediaType:type].firstObject;
        if (!track || !(std::abs(CMTimeGetSeconds(track.timeRange.duration) - CMTimeGetSeconds(end)) < 1.0/fps + 0.001))
            fail(@"Invalid exported track timing");
    }
}

int main(int argc, const char **argv) {
    @autoreleasepool {
        if (argc != 3) fail(@"Expected capture directory and destination");
        NSURL *dir = [NSURL fileURLWithPath:@(argv[1]) isDirectory:YES];
        NSURL *output = [NSURL fileURLWithPath:@(argv[2])];
        auto data = [NSData dataWithContentsOfURL:[dir URLByAppendingPathComponent:@"manifest.json"]];
        NSDictionary *m = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
        if (![m isKindOfClass:NSDictionary.class]) fail(@"Invalid capture manifest");
        for (NSString *key in @[@"width", @"height", @"fps", @"frames", @"duration"])
            if (![m[key] isKindOfClass:NSNumber.class]) fail(@"Missing capture metadata");
        int w = [m[@"width"] intValue], h = [m[@"height"] intValue];
        int fps = [m[@"fps"] intValue], frames = [m[@"frames"] intValue];
        double seconds = [m[@"duration"] doubleValue];
        if (w < 1 || h < 1 || w > 8192 || h > 8192 || fps < 1 || fps > 120 ||
            frames < 1 || !(seconds > 0 && seconds <= 120)) fail(@"Invalid capture parameters");
        CMTime end = CMTimeMakeWithSeconds(seconds, 48000);
        encode(dir, output, w, h, fps, frames, end);
    }
}
