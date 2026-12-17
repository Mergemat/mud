export default function View() {
    return <Panel width={400} height={200} background="#102030">
        <Dial x={20} y={20} width={100} height={100} bind={params.gainDb}
              stroke="#565656" color="#11ffdd" fill="#303030" />
        <Drag x={140} y={20} width={120} height={100} bind={params.mode}>
            <Value width={120} height={100} bind={params.mode} />
        </Drag>
        <Row x={20} y={140} gap={10}>
            <Action width={50} height={40} action="saveA"><Text width={50} height={40}>A</Text></Action>
            <Action width={50} height={40} action="saveB" />
            <Action width={50} height={40} action="recallA" />
            <Action width={50} height={40} action="recallB" />
            <Action width={50} height={40} action="undo" />
            <Action width={50} height={40} action="redo" />
        </Row>
    </Panel>
}
