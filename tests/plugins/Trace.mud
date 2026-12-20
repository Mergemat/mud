// A zero-latency stereo monitor. All measurements live in the optional view.
plugin Trace "Wtrc" {
    view "trace/View.html";
    process { output = input; }
}
