// Encode the rehearsal host's numbered frames and processed audio in isolation.
#import <AVFoundation/AVFoundation.h>
#import <ImageIO/ImageIO.h>
#include <algorithm>
#include <cmath>

[[noreturn]] static void fail(NSString *reason, NSError *error = nil) {
    fprintf(stderr, "Recording failed — %s\n", (error.localizedDescription ?: reason).UTF8String);
    exit(1);
}

static void drawFrame(NSURL *file, CVPixelBufferRef buffer, CGColorSpaceRef color,
                      size_t width, size_t height) {
    CGImageSourceRef source = CGImageSourceCreateWithURL((__bridge CFURLRef)file, nullptr);
    CGImageRef image = source ? CGImageSourceCreateImageAtIndex(source, 0, nullptr) : nullptr;
    if (source) CFRelease(source);
    if (!image || CGImageGetWidth(image) != width || CGImageGetHeight(image) != height)
        fail([@"Invalid frame " stringByAppendingString:file.lastPathComponent]);

    if (CVPixelBufferLockBaseAddress(buffer, 0) != kCVReturnSuccess) fail(@"Cannot lock frame");
    const auto w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer);
    CGContextRef ctx = CGBitmapContextCreate(CVPixelBufferGetBaseAddress(buffer), w, h, 8,
        CVPixelBufferGetBytesPerRow(buffer), color,
        kCGBitmapByteOrder32Little | (CGBitmapInfo)kCGImageAlphaPremultipliedFirst);
    if (!ctx) fail(@"Frame conversion failed");
    // H.264 requires even dimensions. Keep the original pixels at top left.
    CGContextFillRect(ctx, CGRectMake(0, 0, w, h));
    CGContextDrawImage(ctx, CGRectMake(0, h - height, width, height), image);
    CGContextRelease(ctx);
    CGImageRelease(image);
    CVPixelBufferUnlockBaseAddress(buffer, 0);
}

static bool completed(dispatch_semaphore_t done) {
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC)) == 0;
}

static void encode(NSURL *dir, NSURL *temp, int w, int h, int fps, int count, CMTime end) {
    int width = (w + 1) & ~1, height = (h + 1) & ~1;
    NSError *error = nil;
    auto writer = [[AVAssetWriter alloc] initWithURL:temp fileType:AVFileTypeQuickTimeMovie error:&error];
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
    if (![writer startWriting]) fail(@"Encoder unavailable", writer.error);
    [writer startSessionAtSourceTime:kCMTimeZero];
    if (!adapter.pixelBufferPool) fail(@"Missing frame pool");
    CGColorSpaceRef color = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    for (int i = 0; i < count; ++i) @autoreleasepool {
        double limit = NSProcessInfo.processInfo.systemUptime + 15;
        while (!video.readyForMoreMediaData) {
            if (writer.status != AVAssetWriterStatusWriting || NSProcessInfo.processInfo.systemUptime >= limit)
                fail(@"Movie encoder stalled", writer.error);
            [NSThread sleepForTimeInterval:0.002];
        }
        CVPixelBufferRef buffer = nullptr;
        if (CVPixelBufferPoolCreatePixelBuffer(nullptr, adapter.pixelBufferPool, &buffer) != kCVReturnSuccess)
            fail(@"Frame allocation failed");
        drawFrame([dir URLByAppendingPathComponent:[NSString stringWithFormat:@"%06d.png", i]], buffer, color, w, h);
        BOOL ok = [adapter appendPixelBuffer:buffer withPresentationTime:CMTimeMake(i, fps)];
        CVPixelBufferRelease(buffer);
        if (!ok) fail(@"Frame submission failed", writer.error);
    }
    CGColorSpaceRelease(color);
    [writer endSessionAtSourceTime:end];
    [video markAsFinished];
    auto done = dispatch_semaphore_create(0);
    [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
    if (!completed(done) || writer.status != AVAssetWriterStatusCompleted)
        fail(@"Movie encoding timed out", writer.error);
}

static void mux(NSURL *video, NSURL *audio, NSURL *output, CMTime end, int fps) {
    auto mix = [AVMutableComposition composition];
    NSArray *types = @[AVMediaTypeVideo, AVMediaTypeAudio];
    for (AVMediaType type in types) {
        NSURL *url = [type isEqual:AVMediaTypeVideo] ? video : audio;
        auto asset = [AVURLAsset URLAssetWithURL:url options:nil];
        AVAssetTrack *input = [asset tracksWithMediaType:type].firstObject;
        auto track = [mix addMutableTrackWithMediaType:type preferredTrackID:kCMPersistentTrackID_Invalid];
        if (!input || !track) fail([@"Missing track " stringByAppendingString:type]);
        NSError *error = nil;
        auto range = CMTimeRangeMake(kCMTimeZero, CMTimeMinimum(end, input.timeRange.duration));
        if (![track insertTimeRange:range ofTrack:input atTime:kCMTimeZero error:&error])
            fail(@"Cannot insert track", error);
    }
    auto session = [[AVAssetExportSession alloc] initWithAsset:mix presetName:AVAssetExportPresetPassthrough];
    if (!session) fail(@"Cannot mux recording");
    session.outputURL = output;
    session.outputFileType = AVFileTypeQuickTimeMovie;
    auto done = dispatch_semaphore_create(0);
    [session exportAsynchronouslyWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
    if (!completed(done) || session.status != AVAssetExportSessionStatusCompleted)
        fail(@"Movie export timed out", session.error);
    auto movie = [AVURLAsset URLAssetWithURL:output options:nil];
    for (AVMediaType type in types) {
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
        NSURL *temp = [output.URLByDeletingLastPathComponent URLByAppendingPathComponent:@"frames.mov"];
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
        encode(dir, temp, w, h, fps, frames, end);
        mux(temp, [dir URLByAppendingPathComponent:@"audio.wav"], output, end, fps);
    }
}
