// Require immutable, calibrated snapshots with interpolation on both channels.
// Deliberately nonzero imaginary DC and Nyquist must be discarded.
plugin ComplexProbe "Qscp" {
    spectral 512 {
        let near = bin - 1.25;
        let far = bin + 2.5;
        let bright = binMag(near) + otherBinMag(far);
        let tilt = 0.2 + magnitude + 0.5 * otherMagnitude;
        realOut = -imag * tilt + otherReal * 0.25
                  + 0.125 * (binReal(near) - otherBinImag(far)) + 0.5 * bright;
        imagOut = real * tilt + otherImag * 0.25
                  + 0.125 * (binImag(far) + otherBinReal(near)) - 0.375 * bright;
    }
}
