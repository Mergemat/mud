plugin Sideways { code: "Wsdw" }

param width = 1.35 in 0..2 { smooth: 15ms }

fn process(l, r) {
    let mid = (l + r) * 0.5
    let side = tap("difference", (l - r) * 0.5)
    (mid + side * width, mid - side * width)
}
