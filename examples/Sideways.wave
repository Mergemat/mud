plugin Sideways "Wsdw" {
    param width: Float = 1.35 in 0..2 smooth 15ms;
    process {
        let mid = (input + other) * 0.5;
        let side = (input - other) * 0.5;
        observe difference = side;
        output = mid + side * width;
    }
}
