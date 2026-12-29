// The League client phase is independent of the optional team analysis feed.
export function gamePhaseLabel(phase: string, english: boolean) {
  switch (phase) {
    case 'Lobby': return english ? 'In lobby' : '当前在大厅'
    case 'Matchmaking': return english ? 'Finding match' : '正在匹配'
    case 'ReadyCheck': return english ? 'Match found' : '对局确认中'
    case 'ChampSelect': return english ? 'Champion select' : '选人阶段'
    case 'GameStart': return english ? 'Starting match' : '正在进入对局'
    case 'InProgress': return english ? 'In a match' : '对局进行中'
    case 'Reconnect': return english ? 'Reconnect available' : '可重新连接对局'
    case 'WatchInProgress': return english ? 'Spectating' : '正在观战'
    case 'WaitingForStats': return english ? 'Waiting for results' : '正在等待战绩'
    case 'PreEndOfGame':
    case 'EndOfGame': return english ? 'Post-game' : '对局结算中'
    case 'TerminatedInError': return english ? 'Match interrupted' : '对局异常中止'
    default: return english ? 'League client connected' : '客户端已连接'
  }
}
