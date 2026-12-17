// Native capture is deliberately independent of the desktop and system audio.
import AVFoundation
import ImageIO
import Foundation

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ text: String) { description = text }
}
func check(_ ok: Bool, _ message: @autoclosure () -> String) throws {
    if !ok { throw Failure(message()) }
}
func encode() throws {
    let source = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
    let result = URL(fileURLWithPath: CommandLine.arguments[2])
    let temp = result.deletingLastPathComponent().appendingPathComponent("frames.mov")
    let manifest = try Data(contentsOf:source.appendingPathComponent("manifest.json"))
    guard let m = try JSONSerialization.jsonObject(with:manifest) as? [String:Any],
          let w = m["width"] as? Int, let h = m["height"] as? Int,
          let fps = m["fps"] as? Int, let count = m["frames"] as? Int,
          let seconds = m["duration"] as? Double else { throw Failure("Invalid capture manifest") }
    // Pad odd dimensions along the bottom/right for H.264's chroma planes.
    let width = (w+1) & ~1, height = (h+1) & ~1
    let writer = try AVAssetWriter(url:temp,fileType:.mov)
    let video = AVAssetWriterInput(mediaType:.video,outputSettings:[
        AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height,
        AVVideoCompressionPropertiesKey:[AVVideoAverageBitRateKey: max(1_000_000,min(40_000_000,width*height*fps/3)),
                                         AVVideoAllowFrameReorderingKey:false]])
    let pixel = kCVPixelFormatType_32BGRA
    let adapter = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput:video,sourcePixelBufferAttributes:[
        kCVPixelBufferPixelFormatTypeKey as String:pixel,kCVPixelBufferWidthKey as String:width,
        kCVPixelBufferHeightKey as String:height,kCVPixelBufferIOSurfacePropertiesKey as String:[:]])
    try check(writer.canAdd(video),"Unsupported encoder settings")
    writer.add(video)
    try check(writer.startWriting(),writer.error?.localizedDescription ?? "Encoder unavailable")
    writer.startSession(atSourceTime:.zero)
    guard let pool = adapter.pixelBufferPool else { throw Failure("No frame pool") }
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    for i in 0..<count {
        try autoreleasepool {
            let url = source.appendingPathComponent(String(format:"%06d.png",i))
            guard let png = CGImageSourceCreateWithURL(url as CFURL,nil),
                  let image = CGImageSourceCreateImageAtIndex(png,0,nil) else { throw Failure("Cannot read frame \(i)") }
            let limit = Date().addingTimeInterval(15)
            while !video.isReadyForMoreMediaData {
                try check(writer.status == .writing && Date()<limit,writer.error?.localizedDescription ?? "Movie encoder stalled")
                Thread.sleep(forTimeInterval:0.002)
            }
            var slot:CVPixelBuffer?
            guard CVPixelBufferPoolCreatePixelBuffer(nil,pool,&slot)==kCVReturnSuccess, let buffer=slot else { throw Failure("Frame allocation failed") }
            CVPixelBufferLockBaseAddress(buffer,[])
            do {
                defer { CVPixelBufferUnlockBaseAddress(buffer,[]) }
                guard let ctx=CGContext(data:CVPixelBufferGetBaseAddress(buffer),width:width,height:height,bitsPerComponent:8,
                    bytesPerRow:CVPixelBufferGetBytesPerRow(buffer),space:space,
                    bitmapInfo:CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue)
                    else { throw Failure("Frame conversion failed") }
                ctx.fill(CGRect(x:0,y:0,width:width,height:height))
                ctx.draw(image,in:CGRect(x:0,y:height-h,width:w,height:h))
            }
            try check(adapter.append(buffer,withPresentationTime:CMTime(value:Int64(i),timescale:Int32(fps))),
                      writer.error?.localizedDescription ?? "Frame submission failed")
        }
    }
    let end = CMTime(seconds:seconds,preferredTimescale:48000)
    writer.endSession(atSourceTime:end)
    video.markAsFinished()
    let done = DispatchSemaphore(value:0)
    writer.finishWriting { done.signal() }
    try check(done.wait(timeout:.now()+60) == .success && writer.status == .completed,
              writer.error?.localizedDescription ?? "Movie encoding timed out")
    let mix = AVMutableComposition()
    for (type,url) in [(AVMediaType.video,temp),(.audio,source.appendingPathComponent("audio.wav"))] {
        let asset = AVURLAsset(url:url)
        guard let input = asset.tracks(withMediaType:type).first,
              let track = mix.addMutableTrack(withMediaType:type,preferredTrackID:kCMPersistentTrackID_Invalid)
              else {throw Failure("Missing \(type.rawValue) track")}
        try track.insertTimeRange(CMTimeRange(start:.zero,duration:min(end,input.timeRange.duration)),of:input,at:.zero)
    }
    guard let session = AVAssetExportSession(asset:mix,presetName:AVAssetExportPresetPassthrough) else {throw Failure("Cannot mux recording")}
    session.outputURL=result
    session.outputFileType = .mov
    session.exportAsynchronously {done.signal()}
    try check(done.wait(timeout:.now()+60) == .success && session.status == .completed,
              session.error?.localizedDescription ?? "Movie export timed out")
    let movie = AVURLAsset(url:result)
    for type in [AVMediaType.video,.audio] {
        guard let track=movie.tracks(withMediaType:type).first,
              abs(track.timeRange.duration.seconds-seconds)<1.0/Double(fps)+0.001 else {
            throw Failure("Invalid exported track timing")
        }
    }
}
do {try encode()} catch {fputs("Recording failed — \(error)\n",stderr);exit(1)}
