import "./Panel.css";

export default function View() {
  return (
    <Panel width={900} height={560} background="#ebe5d3">
      <Box className="enamel" width={900} height={560} />
      <Screw x={14} y={14} />
      <Screw x={872} y={14} />
      <Screw x={14} y={532} />
      <Screw x={872} y={532} />
      <Nameplate />
      <Monitor />
      <Row x={59.5} y={332} gap={47}>
        <Knob label="DRIVE" param={params.drive} digits={1} ink="#c83611" cap="cap lacquer" hub="crown lacquer-center" />
        <Knob label="BIAS" param={params.bias} digits={2} ink="#282722" cap="cap" hub="crown" />
        <Knob label="MIX" param={params.mix} digits={2} ink="#282722" cap="cap" hub="crown" />
        <Knob label="TRIM" param={params.trim} digits={1} ink="#282722" cap="cap" hub="crown" />
      </Row>
      <Row x={242.5} y={351} gap={206}>
        <Box className="divider" />
        <Box className="divider" />
        <Box className="divider" />
      </Row>
    </Panel>
  );
}

function Screw({ x, y }: { x: number; y: number }) {
  return (
    <Group x={x} y={y}>
      <Ellipse y={1} width={14} height={14} fill="#fffcef" />
      <Ellipse width={14} height={14} fill="#696257" endColor="#b0a996" />
      <Ellipse x={1.5} y={1.5} width={11} height={11} fill="#fffef4" endColor="#a19988" />
      <Path width={14} height={14} d="M4 3 L10 11" stroke="#544e44" strokeWidth={2} />
    </Group>
  );
}

function Nameplate() {
  return (
    <Group x={44} y={22}>
      <Path width={64} height={55} stroke="#dc4118" strokeWidth={6} d="
        M12 14 C43 14 29 5 61 5 M10 23 C41 23 27 14 59 14 M8 32 C39 32 25 23 57 23
        M6 41 C37 41 23 32 55 32 M4 50 C35 50 21 41 53 41" />
      <Path x={68} className="lettering" width={165} height={55} d="
        M0 37 L16 37 Q16 44 25 44 C34 44 36 38 29 36 L17 32 C-3 26 4 1 31 1
        Q55 1 53 18 L37 18 Q37 12 30 12 C22 12 19 18 26 20 L38 24
        C60 31 49 55 23 55 Q-2 55 0 37 Z
        M63 2 L80 2 L69 54 L52 54 Z
        M86 2 L103 2 L95 40 L119 40 L116 54 L75 54 Z
        M114 2 L165 2 L162 16 L145 16 L137 54 L120 54 L128 16 L111 16 Z" />
      <Text className="stamp" x={448} y={9} width={302} height={38}>ASYMMETRIC SATURATOR</Text>
      <Box className="badge" x={762} y={13} width={49} height={30}>
        <Text className="stamp multiple" width={49} height={30}>4×</Text>
      </Box>
    </Group>
  );
}

function Monitor() {
  return (
    <Group x={33} y={93}>
      <Box width={834} height={224} y={2} radius={14} fill="#fffdf2" />
      <Box className="bezel" width={834} height={224} />
      <Box className="glass" x={7} y={7} width={820} height={210} />
      <Group x={53} y={27}>
        <Graticule />
        <Spectrum className="trace input" source={analysis.before} fill="#ffc25518" strokeWidth={1.55} />
        <Spectrum className="trace output" source={analysis.after} fill="#ff521c33" strokeWidth={1.75} />
      </Group>
      <Box x={617} y={24} width={1} height={176} fill="#ffebc14a" />
      <Group x={638} y={20}>
        <ScopeGrid />
        <Text className="legend input">IN</Text>
        <Readout className="legend peak input" x={58} source={analysis.inPeak} />
        <Waveform className="scope input" y={24} source={analysis.inWave} />
      </Group>
      <Group x={638} y={116}>
        <ScopeGrid />
        <Text className="legend output">OUT</Text>
        <Readout className="legend peak output" x={58} source={analysis.outPeak} />
        <Waveform className="scope output" y={24} source={analysis.outWave} />
      </Group>
      <Path width={820} height={210} x={7} y={7} fill="#fff8e605" d="M10 2 L495 2 L355 208 L10 208 Q2 208 2 200 L2 10 Q2 2 10 2 Z" />
    </Group>
  );
}

function ScopeGrid() {
  return (
    <Group y={24}>
      <Path className="minor" width={166} height={62} d="M0 0 L166 0 L166 62 L0 62 Z M41.5 0 L41.5 62 M83 0 L83 62 M124.5 0 L124.5 62" />
      <Path className="grid" width={166} height={62} d="M0 31 L166 31" />
    </Group>
  );
}

// Three log decades, 180 px each. Label positions are relative to the trace.
function Graticule() {
  return (
    <Group>
      <Path className="grid" width={540} height={162} d="M0 0 L540 0 L540 162 L0 162 Z M0 40.5 L540 40.5 M0 81 L540 81 M0 121.5 L540 121.5" />
      <Path className="minor" width={540} height={162} d="M0 20 L540 20 M0 61 L540 61 M0 101 L540 101 M0 142 L540 142" />
      <Column x={-39} y={-9} gap={22.5}>
        <Text className="scale db">0</Text>
        <Text className="scale db">−24</Text>
        <Text className="scale db">−48</Text>
        <Text className="scale db">−72</Text>
        <Text className="scale db">−96</Text>
      </Column>
      <Row>
        <Decade a="20" b="50" c="100" />
        <Decade a="200" b="500" c="1k" />
        <Decade a="2k" b="5k" c="10k" />
      </Row>
      <Text className="scale" x={522} y={166}>20k</Text>
    </Group>
  );
}

function Decade({ a, b, c }: { a: string; b: string; c: string }) {
  return (
    <Group width={180}>
      <Path className="grid" width={180} height={162} d="M72 0 L72 162 M126 0 L126 162 M180 0 L180 162" />
      <Path className="minor" width={180} height={162} d="M32 0 L32 162 M54 0 L54 162 M86 0 L86 162 M98 0 L98 162 M108 0 L108 162 M118 0 L118 162" />
      <Text className="scale" x={-18} y={166}>{a}</Text>
      <Text className="scale" x={54} y={166}>{b}</Text>
      <Text className="scale" x={108} y={166}>{c}</Text>
    </Group>
  );
}

function Knob({ label, param, digits, ink, cap, hub }: {
  label: string; param: Param; digits: number; ink: string; cap: string; hub: string
}) {
  return (
    <Group width={160}>
      <Text className="caption" color={ink}>{label}</Text>
      <Group y={24}>
        <Ticks />
        <Ellipse x={17} y={27} width={130} height={126} fill="#45230606" />
        <Ellipse x={19} y={28} width={126} height={123} fill="#45230609" />
        <Ellipse x={21} y={29} width={122} height={120} fill="#321c090d" />
        <Ellipse x={24} y={31} width={116} height={115} fill="#321c0913" />
        <Ellipse x={25} y={31} width={112} height={112} fill="#1d110b24" />
        <Ellipse x={26} y={30} width={110} height={110} fill="#1d110b43" />
        <Ellipse x={26} y={28} width={108} height={108} fill={ink} />
        <Ellipse className="barrel" x={26} y={28} width={108} height={108} />
        <Knurl />
        <Ellipse className="rim" fill={ink} x={30} y={30} width={100} height={100} />
        <Dial className={cap} bind={param} x={32} y={32} width={96} height={96} />
        <Ellipse className={hub} x={63} y={63} width={34} height={34} />
        <Ellipse x={34.5} y={34.5} width={91} height={91} stroke={ink} strokeWidth={6.5} />
        <Ellipse x={38} y={38} width={84} height={84} stroke="#170b0552" />
        <Path x={31} y={31} width={98} height={98} d="M0 49 C0 22 22 0 49 0 C76 0 98 22 98 49" stroke="#fff3db83" strokeWidth={2} />
        <Path x={34} y={34} width={92} height={92} d="M6 25 C21 -6 71 -6 86 25" stroke="#fff6e435" strokeWidth={4} />
      </Group>
      <Value className="caption setting" y={172} color={ink} bind={param} decimals={digits} />
    </Group>
  );
}

// Fixed 270° scale around the native dial, centred at (80, 80).
function Ticks() {
  return (
    <Group>
      <Path className="graduations" width={160} height={160} d="
        M31.3 118.4 L28.2 120.9 M27.1 112.4 L23.7 114.5 M23.7 106 L20.1 107.6 M21 99.2 L17.2 100.4 M18.2 84.9 L14.2 85.2
        M18 77.6 L14.1 77.4 M18.8 70.3 L14.8 69.7 M20.3 63.2 L16.5 62.1 M25.9 49.7 L22.4 47.8 M29.8 43.6 L26.6 41.2
        M34.5 37.9 L31.5 35.2 M39.7 32.9 L37.1 29.8 M51.9 24.8 L50 21.2 M58.5 21.8 L57.2 18.1 M65.5 19.7 L64.6 15.8
        M72.7 18.4 L72.2 14.5 M87.3 18.4 L87.8 14.5 M94.5 19.7 L95.4 15.8 M101.5 21.8 L102.8 18.1 M108.1 24.8 L110 21.2
        M120.3 32.9 L122.9 29.8 M125.5 37.9 L128.5 35.2 M130.2 43.6 L133.4 41.2 M134.1 49.7 L137.6 47.8 M139.7 63.2 L143.5 62.1
        M141.2 70.3 L145.2 69.7 M142 77.6 L145.9 77.4 M141.8 84.9 L145.8 85.2 M139 99.2 L142.8 100.4 M136.3 106 L139.9 107.6
        M132.9 112.4 L136.3 114.5 M128.7 118.4 L131.8 120.9" />
      <Path className="indices" width={160} height={160} d="
        M36.9 123.1 L29.8 130.2 M20.2 91.9 L10.4 93.9 M23.6 56.7 L14.4 52.8 M46.1 29.3 L40.6 21 M80 19 L80 9
        M113.9 29.3 L119.4 21 M136.4 56.7 L145.6 52.8 M139.8 91.9 L149.6 93.9 M123.1 123.1 L130.2 130.2" />
    </Group>
  );
}

function Knurl() {
  return (
    <Path className="flutes" width={160} height={160} d="
        M80 34 L80 28.6 M84.2 34.2 L84.7 28.8 M88.3 34.7 L89.3 29.4 M92.4 35.6 L93.8 30.4 M96.4 36.9 L98.3 31.8
        M100.3 38.5 L102.6 33.6 M104 40.4 L106.7 35.8 M107.5 42.7 L110.6 38.3 M110.9 45.2 L114.3 41.1 M113.9 48.1 L117.8 44.2
        M116.8 51.1 L120.9 47.7 M119.3 54.5 L123.7 51.4 M121.6 58 L126.2 55.3 M123.5 61.7 L128.4 59.4 M125.1 65.6 L130.2 63.7
        M126.4 69.6 L131.6 68.2 M127.3 73.7 L132.6 72.7 M127.8 77.8 L133.2 77.3 M128 82 L133.4 82 M127.8 86.2 L133.2 86.7
        M127.3 90.3 L132.6 91.3 M126.4 94.4 L131.6 95.8 M125.1 98.4 L130.2 100.3 M123.5 102.3 L128.4 104.6 M121.6 106 L126.2 108.7
        M119.3 109.5 L123.7 112.6 M116.8 112.9 L120.9 116.3 M113.9 115.9 L117.8 119.8 M110.9 118.8 L114.3 122.9 M107.5 121.3 L110.6 125.7
        M104 123.6 L106.7 128.2 M100.3 125.5 L102.6 130.4 M96.4 127.1 L98.3 132.2 M92.4 128.4 L93.8 133.6 M88.3 129.3 L89.3 134.6
        M84.2 129.8 L84.7 135.2 M80 130 L80 135.4 M75.8 129.8 L75.3 135.2 M71.7 129.3 L70.7 134.6 M67.6 128.4 L66.2 133.6
        M63.6 127.1 L61.7 132.2 M59.7 125.5 L57.4 130.4 M56 123.6 L53.3 128.2 M52.5 121.3 L49.4 125.7 M49.1 118.8 L45.7 122.9
        M46.1 115.9 L42.2 119.8 M43.2 112.9 L39.1 116.3 M40.7 109.5 L36.3 112.6 M38.4 106 L33.8 108.7 M36.5 102.3 L31.6 104.6
        M34.9 98.4 L29.8 100.3 M33.6 94.4 L28.4 95.8 M32.7 90.3 L27.4 91.3 M32.2 86.2 L26.8 86.7 M32 82 L26.6 82
        M32.2 77.8 L26.8 77.3 M32.7 73.7 L27.4 72.7 M33.6 69.6 L28.4 68.2 M34.9 65.6 L29.8 63.7 M36.5 61.7 L31.6 59.4
        M38.4 58 L33.8 55.3 M40.7 54.5 L36.3 51.4 M43.2 51.1 L39.1 47.7 M46.1 48.1 L42.2 44.2 M49.1 45.2 L45.7 41.1
        M52.5 42.7 L49.4 38.3 M56 40.4 L53.3 35.8 M59.7 38.5 L57.4 33.6 M63.6 36.9 L61.7 31.8 M67.6 35.6 L66.2 30.4
        M71.7 34.7 L70.7 29.4 M75.8 34.2 L75.3 28.8" />
  );
}
