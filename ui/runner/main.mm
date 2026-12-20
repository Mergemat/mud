// One offscreen WebKit process per snapshot or playback check.
#import <AppKit/AppKit.h>
#import <JavaScriptCore/JavaScriptCore.h>
#import <WebKit/WebKit.h>
#include <cmath>
#include <initializer_list>

static NSString *const usage =
    @"Usage: ui/runner/run.sh EDITOR.html [--out PNG] [--width N] [--height N] [--scale 1|2]\n"
     "       [--set id=value ...] [--script FILE.js] [--timeout SECONDS]\n"
     "       ui/runner/run.sh EDITOR.html [--player] --sizes 640x400,900x560 [--canvas] [--shots DIR]\n"
     "       ui/runner/run.sh PLAYER.html --player [--width N] [--height N] [--out FILE.png]\n"
     "       ui/runner/run.sh PLAYER.html --play [--script FILE.js [--timeline]]\n"
     "Render a MUD preview in a private WKWebView. Default viewport 900 x 560, timeout 15 s.\n"
     "The script may be one expression or an async function body returning a JSON value.";

[[noreturn]] static void finish(NSDictionary *report) {
    NSArray *errors = report[@"errors"];
    NSMutableDictionary *result = errors.count
        ? [@{@"errors":errors, @"error":errors.firstObject} mutableCopy] : report.mutableCopy;
    result[@"ok"] = @(errors.count == 0);
    NSData *data = [NSJSONSerialization dataWithJSONObject:result
        options:NSJSONWritingSortedKeys | NSJSONWritingWithoutEscapingSlashes error:nil];
    FILE *stream = errors.count ? stderr : stdout;
    if (!data || fwrite(data.bytes, 1, data.length, stream) != data.length || fputc('\n', stream) == EOF) {
        fputs("{\"ok\":false,\"error\":{\"code\":\"UI_JSON\",\"message\":\"Could not write report\"}}\n", stderr);
        exit(1);
    }
    exit(errors.count ? 1 : 0);
}

[[noreturn]] static void fail(NSString *code, NSString *message) {
    finish(@{@"errors": @[@{@"code":code, @"message":message}]});
}

[[noreturn]] static void invalid(NSString *message) { fail(@"UI_USAGE", message); }

static NSString *readFile(NSString *path) {
    NSURL *url = [NSURL fileURLWithPath:path];
    NSNumber *regular = nil;
    NSError *error = nil;
    [url getResourceValue:&regular forKey:NSURLIsRegularFileKey error:&error];
    if (!regular.boolValue) fail(@"UI_IO", [@"Expected a regular file at " stringByAppendingString:path]);
    auto text = [NSString stringWithContentsOfURL:url encoding:NSUTF8StringEncoding error:&error];
    if (!text) fail(@"UI_IO", [NSString stringWithFormat:@"%@ — %@", path, error.localizedDescription]);
    return text;
}

// Parse both expressions and function bodies without executing the author's code.
static NSString *testFunction(NSString *path, bool timeline) {
    NSString *source = readFile(path);
    NSString *expression = [source stringByReplacingOccurrencesOfString:@";\\s*$" withString:@""
        options:NSRegularExpressionSearch range:NSMakeRange(0, source.length)];
    NSString *prefix = timeline ? @"async (MUDTest) => " : @"async () => ";
    JSContext *context = [JSContext new];
    JSValueRef error = nullptr;
    for (NSString *variant in @[[NSString stringWithFormat:@"%@(\n%@\n)", prefix, expression],
                                [NSString stringWithFormat:@"%@{\n%@\n}", prefix, source]]) {
        JSStringRef code = JSStringCreateWithCFString((__bridge CFStringRef)variant);
        bool valid = JSCheckScriptSyntax(context.JSGlobalContextRef, code, nullptr, 1, &error);
        JSStringRelease(code);
        if (valid) return variant;
    }
    auto exception = [JSValue valueWithJSValueRef:error inContext:context];
    NSMutableDictionary *diagnostic = [@{@"code":@"UI_SCRIPT", @"file":path,
                         @"message":exception.toString ?: @"Invalid test script"} mutableCopy];
    int line = [exception[@"line"] toInt32], col = [exception[@"column"] toInt32];
    if (line > 1) diagnostic[@"line"] = @(MIN((NSUInteger)line-1, [source componentsSeparatedByString:@"\n"].count));
    if (col > 0) diagnostic[@"column"] = @(col);
    finish(@{@"errors":@[diagnostic]});
}

static int dimension(NSString *s, int limit = 4096) {
    const char *start = s.UTF8String;
    char *end = nullptr;
    long n = strtol(start, &end, 10);
    return *start && !isspace(static_cast<unsigned char>(*start)) && !*end && n >= 1 && n <= limit ? int(n) : 0;
}

static NSNumber *number(NSString *s) {
    const char *start = s.UTF8String;
    char *end = nullptr;
    double n = strtod(start, &end);
    if (!*start || isspace(static_cast<unsigned char>(*start)) || *end) return nil;
    if (!std::isfinite(n)) invalid(@"Expected a finite value");
    return @(n);
}

struct Options {
    int width = 900, height = 560, scale = 2;
    double timeout = 15;
    bool canvas = false, player = false, play = false, timeline = false;
    NSMutableArray<NSValue *> *sizes = [NSMutableArray array];
    NSMutableArray *changes = [NSMutableArray array];
    NSMutableDictionary *exports = [NSMutableDictionary dictionary];
    NSNumber *seconds = nil, *history = nil;
    NSURL *output = nil, *shots = nil;
    NSString *file = nil, *script = nil, *bridge = nil;
    NSString *html = nil, *test = nil, *probe = nil;

    void parse(NSArray<NSString *> *args) {
        if (args.count < 2) invalid(usage);
        for (NSUInteger i = 2; i < args.count; ++i) {
            NSString *arg = args[i];
            auto value = [&]() -> NSString * {
                if (++i >= args.count || !args[i].length || [args[i] hasPrefix:@"--"])
                    invalid([@"Missing value for " stringByAppendingString:arg]);
                return args[i];
            };
            if ([arg isEqual:@"--help"] || [arg isEqual:@"-h"]) { puts(usage.UTF8String); exit(0); }
            if ([arg isEqual:@"--json"]) continue;
            if ([arg isEqual:@"--play"]) play = true;
            else if ([arg isEqual:@"--player"]) player = true;
            else if ([arg isEqual:@"--timeline"]) timeline = true;
            else if ([arg isEqual:@"--canvas"]) canvas = true;
            else if ([arg isEqual:@"--script"]) script = value();
            else if ([arg isEqual:@"--bridge"]) bridge = value();
            else if ([arg isEqual:@"--shots"]) shots = [NSURL fileURLWithPath:value() isDirectory:YES];
            else if ([arg isEqual:@"--out"]) {
                output = [NSURL fileURLWithPath:value()];
                if (![output.pathExtension.lowercaseString isEqual:@"png"]) invalid(@"--out requires a .png path");
            } else if ([arg isEqual:@"--export-input"] || [arg isEqual:@"--export-reference"]) {
                NSString *path = value();
                auto info = [NSFileManager.defaultManager attributesOfItemAtPath:path error:nil];
                NSData *data = [info.fileType isEqual:NSFileTypeRegular] && info.fileSize == 88258
                    ? [NSData dataWithContentsOfFile:path] : nil;
                if (data.length != 88258) fail(@"UI_IO", @"Expected the 11,025-frame stereo WAV validation fixture");
                exports[[arg isEqual:@"--export-input"] ? @"input" : @"reference"] = [data base64EncodedStringWithOptions:0];
            } else if ([arg isEqual:@"--time"] || [arg isEqual:@"--history"]) {
                bool time = [arg isEqual:@"--time"];
                int limit = time ? 30 : 6;
                NSNumber *t = number(value());
                if (t.doubleValue <= 0 || t.doubleValue > limit)
                    invalid([NSString stringWithFormat:@"Expected positive %@ up to %d seconds", arg, limit]);
                if (time) seconds = t; else history = t;
            } else if ([arg isEqual:@"--sizes"]) {
                for (NSString *item in [value() componentsSeparatedByString:@","]) {
                    NSArray *pair = [item componentsSeparatedByString:@"x"];
                    int w = dimension(pair.firstObject), h = dimension(pair.lastObject);
                    if (sizes.count >= 12 || pair.count != 2 || !w || !h)
                        invalid(@"Use up to 12 sizes like 640x400,900x560");
                    [sizes addObject:[NSValue valueWithSize:NSMakeSize(w,h)]];
                }
            } else if ([arg isEqual:@"--width"] || [arg isEqual:@"--height"]) {
                int n = dimension(value());
                if (!n) invalid([arg stringByAppendingString:@" must be an integer between 1 and 4096"]);
                if ([arg isEqual:@"--width"]) width = n; else height = n;
            } else if ([arg isEqual:@"--scale"]) {
                scale = dimension(value(), 2);
                if (!scale) invalid(@"--scale must be 1 or 2");
            } else if ([arg isEqual:@"--timeout"]) {
                timeout = number(value()).doubleValue;
                if (timeout < 0.1 || timeout > 300) invalid(@"--timeout must be between 0.1 and 300 seconds");
            } else if ([arg isEqual:@"--set"]) {
                NSString *pair = value();
                NSUInteger sep = [pair rangeOfString:@"="].location;
                if (sep == NSNotFound || !sep || sep+1 == pair.length) invalid(@"Expected --set id=value");
                NSString *v = [pair substringFromIndex:sep+1];
                [changes addObject:@{@"id":[pair substringToIndex:sep], @"value":(id)number(v) ?: v}];
            } else {
                if (file || [arg hasPrefix:@"-"]) invalid([NSString stringWithFormat:@"Unexpected argument '%@'\n%@",arg,usage]);
                file = arg;
            }
        }
        if (!file) invalid(usage);
        if (exports.count && (!play || exports.count != 2)) invalid(@"Export validation needs --play and both reference files");
        if (timeline && (!play || !script)) invalid(@"--timeline requires --play and --script");
        if (shots && !sizes.count) invalid(@"--shots requires --sizes");
        if (canvas && play) invalid(@"--canvas is for snapshot checks");
        if (history || seconds) {
            if (!player) invalid(@"HTML replay requires --player");
            if (!history) history = @0.2;
        }
        if (sizes.count) {
            if (play || output) invalid(@"--sizes cannot be used with --play or --out");
            width = sizes.firstObject.sizeValue.width;
            height = sizes.firstObject.sizeValue.height;
        }
        if (play && (changes.count || output)) invalid(@"--play cannot be combined with --set or --out");
        if (bridge && (player || play)) invalid(@"Web players already include their own bridge");
        for (NSString *path : {file, script, bridge})
            if (path && [output.URLByStandardizingPath isEqual:[NSURL fileURLWithPath:path].URLByStandardizingPath])
                invalid(@"--out must differ from the input files");
        html = readFile(file);
        if (player && (play || ![html containsString:@"id=\"wasm\""] || ![html containsString:@"id=\"editor\""]))
            invalid(@"Use the .html player from mud web, or the .mud source for editor snapshots");
        if (script) test = testFunction(script, timeline);
        auto helper = [&](NSString *name) {
            return readFile([args[1].stringByDeletingLastPathComponent stringByAppendingPathComponent:name]);
        };
        auto parts = [NSMutableArray arrayWithObject:play ? helper(@"play.js") : readFile(args[1])];
        if (!play) [parts addObject:helper(@"layout.js")];
        if (canvas) [parts addObject:helper(@"canvas.js")];
        if (history) [parts addObject:[NSString stringWithFormat:@"if (window === top) {\n%@\n}", helper(@"replay.js")]];
        if (bridge) [parts addObject:readFile(bridge)];
        probe = [parts componentsJoinedByString:@"\n"];
    }
};

// Keep animation frames running offscreen, with a fixed Retina backing store.
@interface RenderWindow : NSWindow
@end
@implementation RenderWindow
- (BOOL)isVisible { return YES; }
- (NSWindowOcclusionState)occlusionState { return NSWindowOcclusionStateVisible; }
- (CGFloat)backingScaleFactor { return 2; }
@end

static NSData *encodePNG(NSImage *image, size_t width, size_t height, NSSize points, int scale) {
    CGImageRef source = [image CGImageForProposedRect:nullptr context:nil hints:nil];
    if (!source) fail(@"UI_SNAPSHOT", @"WebKit returned no bitmap");
    size_t w = CGImageGetWidth(source), h = CGImageGetHeight(source);
    CGImageRef scaled = nullptr;
    if (w != width || h != height) {
        // Odd viewports cannot be represented as integer half-points at 1x.
        if (scale != 1 || w != 2*width || h != 2*height)
            fail(@"UI_SNAPSHOT", [NSString stringWithFormat:@"WebKit returned %zu × %zu, expected %zu × %zu",w,h,width,height]);
        auto color = CGColorSpaceCreateDeviceRGB();
        auto ctx = CGBitmapContextCreate(nullptr, width, height, 8, 0, color, kCGImageAlphaPremultipliedLast);
        CGColorSpaceRelease(color);
        if (!ctx) fail(@"UI_SNAPSHOT", @"Cannot allocate the 1x bitmap");
        CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
        CGContextDrawImage(ctx, CGRectMake(0,0,width,height), source);
        scaled = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        if (!scaled) fail(@"UI_SNAPSHOT", @"Cannot produce a 1x PNG");
    }
    auto bitmap = [[NSBitmapImageRep alloc] initWithCGImage:scaled ?: source];
    if (scaled) CGImageRelease(scaled);
    bitmap.size = points;
    NSData *png = [bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
    if (!png) fail(@"UI_SNAPSHOT", @"PNG encoding failed");
    return png;
}

@interface Runner : NSObject <WKNavigationDelegate> {
    Options opts;
    RenderWindow *window;
    WKWebView *view;
    NSURL *origin;
    NSString *stage;
    BOOL started;
    NSMutableDictionary *report;
    NSMutableArray *rows;
}
- (void)start;
@end

@implementation Runner
- (instancetype)init {
    if (!(self = [super init])) return nil;
    opts.parse(NSProcessInfo.processInfo.arguments);
    origin = [NSURL URLWithString:@"mud-editor://local/editor.html"];
    return self;
}

- (void)start {
    NSRect bounds = NSMakeRect(0, 0, opts.width, opts.height);
    window = [[RenderWindow alloc] initWithContentRect:bounds styleMask:NSWindowStyleMaskBorderless
        backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    auto config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    config.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeAll;
    [config.userContentController addUserScript:[[WKUserScript alloc] initWithSource:opts.probe
        injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:!opts.play && !opts.player]];
    if (opts.test) {
        // Keep exactly one line before author code for diagnostic offsets.
        NSString *binding = [NSString stringWithFormat:
            @"if (%@) { window.__mudUITest.timeline = %@; window.__mudUITest.scriptURL = new Error().sourceURL;"
             " window.__mudUITest.script = %@; }",
            opts.player ? @"window !== top" : @"window === top", opts.timeline ? @"true" : @"false", opts.test];
        [config.userContentController addUserScript:[[WKUserScript alloc] initWithSource:binding
            injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:!opts.player]];
    }
    view = [[WKWebView alloc] initWithFrame:bounds configuration:config];
    window.contentView = view;
    view.navigationDelegate = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(opts.timeout*NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        fail(@"UI_TIMEOUT", [NSString stringWithFormat:@"Timed out after %g seconds while %@", self->opts.timeout, self->stage]);
    });
    if (opts.play || opts.player) {
        // Only OfflineAudioContext renders into RAM. Never play through speakers.
        stage = @"disabling media playback";
        __weak Runner *owner = self;
        [view setAllMediaPlaybackSuspended:YES completionHandler:^{
            Runner *runner = owner;
            if (!runner) return;
            runner->stage = @"loading the web player";
            [runner->view loadHTMLString:runner->opts.html baseURL:runner->origin];
        }];
    } else {
        stage = @"loading the editor";
        [view loadHTMLString:opts.html baseURL:origin];
    }
}

- (void)webView:(WKWebView *)sender decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    if ((opts.play || opts.player) && action.targetFrame && !action.targetFrame.mainFrame
        && [action.request.URL.absoluteString isEqual:@"about:srcdoc"]) {
        decide(WKNavigationActionPolicyAllow);
        return;
    }
    if (started || !action.targetFrame.mainFrame || ![action.request.URL isEqual:origin]) {
        decide(WKNavigationActionPolicyCancel);
        fail(@"UI_NAVIGATION", @"Only the input editor may navigate this view");
    }
    started = YES;
    decide(WKNavigationActionPolicyAllow);
}

- (void)webView:(WKWebView *)sender didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    fail(@"UI_LOAD", error.localizedDescription);
}
- (void)webView:(WKWebView *)sender didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    fail(@"UI_LOAD", error.localizedDescription);
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)sender {
    fail(@"UI_LOAD", @"WebKit terminated the editor process");
}

- (void)checkErrors:(NSArray *)errors {
    if (![errors isKindOfClass:NSArray.class] || !errors.count) return;
    NSMutableArray *diagnostics = [NSMutableArray array];
    for (NSDictionary *error in errors) {
        if (![error isKindOfClass:NSDictionary.class]) fail(@"UI_JSON", @"Invalid diagnostic");
        NSMutableDictionary *item = error.mutableCopy;
        NSString *caller = item[@"caller"], *stack = item[@"stack"];
        if ([caller isKindOfClass:NSString.class] && [stack isKindOfClass:NSString.class]) {
            NSString *tag = [NSString stringWithFormat:@"@%@:", caller];
            for (NSString *frame in [stack componentsSeparatedByString:@"\n"]) {
                if (![frame containsString:tag]) continue;
                NSArray *location = [frame componentsSeparatedByString:@":"];
                NSInteger line = [location[location.count-2] integerValue];
                if (line > 1) {
                    item[@"inTest"] = @YES;
                    item[@"line"] = @(line-1);
                    item[@"column"] = @([location.lastObject integerValue]);
                }
                break;
            }
        }
        if ([item[@"inTest"] isEqual:@YES]) item[@"file"] = opts.script;
        else if ([item[@"file"] isEqual:origin.absoluteString]) item[@"file"] = opts.file;
        else if ([item[@"code"] isEqual:@"UI_SCRIPT"] || [item[@"file"] isEqual:@"undefined"]) item[@"file"] = opts.script;
        [item removeObjectsForKeys:@[@"caller", @"inTest"]];
        [diagnostics addObject:item];
    }
    finish(@{@"errors":diagnostics});
}

- (void)call:(NSString *)source arguments:(NSDictionary *)arguments then:(void (^)(id))next {
    [view callAsyncJavaScript:source arguments:arguments inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:^(id value, NSError *error) {
            if (error) {
                NSString *message = error.userInfo[@"WKJavaScriptExceptionMessage"] ?: error.localizedDescription;
                [self checkErrors:@[@{@"code":@"UI_SCRIPT", @"message":message}]];
            }
            next(value);
        }];
}

- (void)capture:(NSURL *)dest width:(int)w height:(int)h then:(void (^)(NSDictionary *))next {
    auto config = [WKSnapshotConfiguration new];
    config.rect = view.bounds;
    config.afterScreenUpdates = YES;
    int scale = opts.scale;
    if (scale == 1 && !(w%2) && !(h%2)) config.snapshotWidth = @(w/2);
    NSString *check = opts.player
        ? @"return window.__mudUITest.errors.concat(...['editor','transport'].map(id => document.getElementById(id)?.contentWindow?.__mudUITest?.errors || []))"
        : @"return window.__mudUITest.errors";
    [view takeSnapshotWithConfiguration:config completionHandler:^(NSImage *image, NSError *error) {
        if (error) fail(@"UI_SNAPSHOT", error.localizedDescription);
        auto png = encodePNG(image, w*scale, h*scale, self->view.bounds.size, scale);
        // Check callbacks that ran during capture before publishing the PNG.
        [self call:check arguments:@{} then:^(id errors) {
            [self checkErrors:errors];
            NSError *io = nil;
            if (![NSFileManager.defaultManager createDirectoryAtURL:dest.URLByDeletingLastPathComponent
                    withIntermediateDirectories:YES attributes:nil error:&io] ||
                ![png writeToURL:dest options:NSDataWritingAtomic error:&io])
                fail(@"UI_IO", [NSString stringWithFormat:@"%@ — %@", dest.path, io.localizedDescription]);
            next(@{@"path":dest.path, @"width":@(w*scale), @"height":@(h*scale), @"scale":@(scale)});
        }];
    }];
}

// Resize the same document after a single script and audio replay. Chain each
// capture to the next layout so the viewport cannot change mid-snapshot.
- (void)layout {
    bool batch = opts.sizes.count > 0;
    NSUInteger index = rows.count;
    if (batch && index == opts.sizes.count) {
        NSMutableDictionary *result = [NSMutableDictionary dictionaryWithObject:rows forKey:@"layouts"];
        for (NSString *key in @[@"script", @"audio_time_s", @"audio_updates", @"errors"])
            result[key] = report[key];
        finish(result);
    }
    NSSize size = batch ? opts.sizes[index].sizeValue : NSMakeSize(opts.width,opts.height);
    int w = size.width, h = size.height;
    stage = [NSString stringWithFormat:@"checking layout at %d×%d", w, h];
    if (batch) [window setContentSize:size];
    [self call:@"return await window.__mudUITest.layout(width, height, player, resized)"
        arguments:@{@"width":@(w), @"height":@(h), @"player":@(opts.player), @"resized":@(batch)}
        then:^(id value) {
            if (![value isKindOfClass:NSDictionary.class]) fail(@"UI_JSON", @"Missing layout report");
            NSMutableDictionary *row = [value mutableCopy];
            [self checkErrors:row[@"errors"]];
            if (batch) {
                [self->rows addObject:row];
                if (!self->opts.shots) { [self layout]; return; }
                NSString *name = [NSString stringWithFormat:@"%02lu-%dx%d.png", index+1, w, h];
                [self capture:[self->opts.shots URLByAppendingPathComponent:name] width:w height:h then:^(NSDictionary *) {
                    row[@"image"] = name;
                    [self layout];
                }];
                return;
            }
            self->report[@"layout"] = row;
            if (!self->opts.output) finish(self->report);
            self->stage = @"capturing the editor";
            [self capture:self->opts.output width:w height:h then:^(NSDictionary *shot) {
                self->report[@"screenshot"] = shot;
                self->report[@"output"] = shot[@"path"];
                finish(self->report);
            }];
        }];
}

- (void)webView:(WKWebView *)sender didFinishNavigation:(WKNavigation *)navigation {
    stage = opts.play ? @"rendering the offline audio graph" : @"running the editor and test";
    NSString *run = opts.player ? @"harness.player(changes, seconds || null, history)"
        : opts.play ? @"harness.run(changes, harness.script, exportWAV)" : @"harness.run(changes, harness.script)";
    NSString *source = [NSString stringWithFormat:
        @"const harness = window.__mudUITest; harness.pending = %@; return await harness.pending;",run];
    [self call:source arguments:@{@"changes":opts.changes, @"exportWAV":opts.exports,
        @"seconds":opts.seconds ?: @0, @"history":opts.history ?: @0} then:^(id value) {
        NSData *data = [value isKindOfClass:NSString.class] ? [value dataUsingEncoding:NSUTF8StringEncoding] : nil;
        id result = data ? [NSJSONSerialization JSONObjectWithData:data options:NSJSONReadingMutableContainers error:nil] : nil;
        if (![result isKindOfClass:NSDictionary.class] || ![result[@"errors"] isKindOfClass:NSArray.class])
            fail(@"UI_JSON", @"The editor did not return a JSON report");
        self->report = result;
        [self checkErrors:result[@"errors"]];
        if (self->opts.play) finish(result);
        self->rows = [NSMutableArray array];
        [self layout];
    }];
}
@end

int main() {
    @autoreleasepool {
        Runner *runner = [Runner new];
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyProhibited];
        dispatch_async(dispatch_get_main_queue(), ^{ [runner start]; });
        [app run];
    }
}
