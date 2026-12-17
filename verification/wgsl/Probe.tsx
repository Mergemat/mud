export default function View() {
    return <Panel width={256} height={128} background="#000000">
        <Shader src="./Probe.wgsl" width={256} height={128} fill="#000000" />
    </Panel>;
}
