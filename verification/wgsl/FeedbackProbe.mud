plugin FeedbackProbe "Fgbp" {
    view "Feedback.mudx";
    param gain: Float = 0.5 in 0..1;
    process { output = input * gain; }
}
