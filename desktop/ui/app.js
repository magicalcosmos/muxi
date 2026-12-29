(() => {
  'use strict';
  const $ = id => document.getElementById(id);
  const IS_MAC = /Mac/i.test(navigator.platform || '') || /Macintosh/i.test(navigator.userAgent || '');
  const IS_WINDOWS = !IS_MAC && (/Win/i.test(navigator.platform || '') || /Windows/i.test(navigator.userAgent || ''));
  // The commit view can be popped out into its own window. Rust tags that window
  // before the page loads; the label check covers builds where the tag is absent.
  const SCM_WINDOW = window.__MUXI_SCM_WINDOW__ === true || (() => {
    try { return window.__TAURI__?.window?.getCurrentWindow?.()?.label === 'scm'; } catch { return false; }
  })();
  if (SCM_WINDOW) document.body.classList.add('scm-window');
  const state = { workspaces: [], active: null, files: [], matches: [], selectedFile: 0, path: null, saved: '', previewKind: null, dbPath: null, dbRequest: 0, sheetPath: null, sheetRequest: 0, docPath: null, docRequest: 0, imageInfo: null, dbData: null, sheetData: null, docData: null, loadingFile: 0, sending: false, reply: null, checkpoints: [], selectedCheckpoint: -1, providerText: null, modelText: null, connectError: false, mode: 'manual', appMode: 'programmer', collapsed: null, tree: null, expanded: new Set(), treeRequest: 0, git: { repo: false, branch: '', branches: [] }, gitError: false, gitChanges: null, conversation: { summary: '', summary_upto: 0, messages: [] }, compactingNode: null, typingNode: null, avatar: '', attachments: [], mention: null, mentionLoading: false, mentionError: null, mentionPaths: new Map(), skills: [], slash: null, mcpServers: [], agentName: '', agentInstructions: '', models: [], ccModels: [], agentRoutes: [], modelChoice: '', defaultModel: '', turnStarted: 0, usage: { input: 0, output: 0 }, tokenTotals: { input: 0, output: 0 }, liveTicker: null, toolCards: new Map(), turnAnchor: null, lastBubble: null };
  const welcomeTemplate = document.querySelector('.welcome')?.cloneNode(true) ?? null;
  // --- Internationalization -------------------------------------------------
  const STRINGS = {
    en: {
      workspaces: 'Workspaces', addWorkspace: 'Add workspace', workspaceList: 'Workspace list',
      files: 'Files', refreshFiles: 'Refresh files', fileTree: 'File tree',
      newWorkspace: 'New workspace', workspaceName: 'Workspace name',
      workspaceNamePlaceholder: 'For example: muxi product',
      newWorkspaceHint: 'Name the workspace, then add its project folders.',
      createWorkspace: 'Create workspace', addProject: 'Add project', removeProject: 'Remove project',
      deleteWorkspace: 'Delete workspace', noProjects: 'No projects yet. Add a project folder.',
      switchProject: 'Switch project', projectChanged: 'Project changed', projectAdded: 'Project added',
      projectRemoved: 'Project removed', projectExists: 'That project is already in this workspace.',
      workspaceCreated: 'Workspace created', workspaceDeleted: 'Workspace deleted', noProject: 'No project',
      waitProject: 'Wait for the current request to finish before changing projects.',
      confirmDeleteWorkspace: 'Delete workspace "{name}"? Files on disk are not deleted.',
      confirmRemoveProject: 'Remove project "{name}" from this workspace? Files on disk are not deleted.',
      copyRelativePath: 'Copy relative path',
      copyAbsolutePath: 'Copy absolute path',
      revealInFolder: 'Reveal in folder',
      relativePathCopied: 'Relative path copied',
      absolutePathCopied: 'Absolute path copied',
      gitBranch: 'Git branch',
      switchBranch: 'Switch branch',
      noGitRepo: 'No Git repository',
      tokenInput: 'Input tokens',
      tokenOutput: 'Output tokens',
      tokenInputTitle: 'Input tokens: {count}',
      tokenOutputTitle: 'Output tokens: {count}',
      tokenUsage: 'Total token usage: input {input}, output {output}',
      noWorkspace: 'No workspace',
      noBranches: 'No local branches',
      branchSwitched: 'Switched to branch {branch}',
      resizePanels: 'Resize editor and assistant panels',
      resizePanelsHint: 'Drag to resize; arrow keys adjust; double-click resets',
      resizeSidebar: 'Resize sidebar',
      resizeSidebarHint: 'Drag to resize the sidebar; arrow keys adjust; double-click resets',
      hideSidebar: 'Hide sidebar (Ctrl B)', showSidebar: 'Show sidebar (Ctrl B)',
      resizeCommitPanel: 'Resize commit panel',
      resizeCommitPanelHint: 'Drag to resize the commit list against the diff; double-click resets',
      collapseEditor: 'Collapse editor', showEditor: 'Show editor',
      collapseChat: 'Collapse AI assistant', showChat: 'Show AI assistant',
      searchFiles: 'Search files', connecting: 'Connecting', preparingWorkspace: 'Preparing workspace',
      workspace: 'Workspace', getStarted: 'Get started', rewind: 'Rewind', saveFile: 'Save file',
      editor: 'File editor', editorTitleInitial: 'Your workspace', editorPathInitial: 'Select a file to start editing.',
      ready: 'Ready', unsavedShort: 'Unsaved', saved: 'Saved', noFileOpen: 'No file open', hasUnsaved: 'Unsaved changes',
      readOnly: 'Read-only', imagePreview: 'Image preview', databasePreview: 'Database preview',
      spreadsheetPreview: 'Spreadsheet preview', documentPreview: 'Document preview',
      previewFit: 'Fit', previewActual: '100%', dbReadOnly: 'Read-only', dbTables: 'Tables',
      worksheets: 'Worksheets', openExternally: 'Open externally',
      openWithDefault: 'Open with default application',
      sheetTabCount: '{count} sheets · {size}', sheetEmpty: 'This workbook has no worksheets.',
      sheetRows: '{shown} of {total} rows · {columns} columns',
      sheetRowsAll: '{total} rows × {columns} columns', sheetNoRows: 'This sheet is empty.',
      docStats: '{count} blocks · {size}', docEmpty: 'This document has no visible content.',
      docTruncated: 'Large document: preview truncated.',
      dbTableCount: '{count} tables · {size}', dbEmpty: 'No tables in this database.',
      dbView: 'VIEW', dbTableKind: 'table',
      dbRows: '{shown} of {total} rows', dbRowsAll: '{total} rows', dbNoRows: 'This table has no rows.',
      startIdea: 'Start with an idea', startIdeaHint: 'Open a file to edit code, or explore with AI on the right.',
      findFiles: 'Find files', fileContent: 'File content', completionSuggestions: 'Completion suggestions',
      vimCommand: 'Vim command', plainText: 'PLAIN TEXT',
      formatCode: 'Format code', formatDone: 'Code formatted', formatNoChange: 'Already formatted',
      formatUnsupported: 'Formatting is not supported for this file type.', formatFailed: 'Formatting failed.',
      chat: 'Chat', aiAssistant: 'AI Assistant', aiAssistantSub: 'Here to help',
      welcomeTitle: 'Hi, how can I help?', welcomeHint: 'Ask questions, explore code, or build something together.',
      inputMessage: 'Message', promptPlaceholder: 'Ask, create, or start a task. @ to attach project files.',
      sendHint: 'Enter to send · Shift+Enter for newline', sendMessage: 'Send message',
      stopGenerating: 'Stop generating', generationStopped: 'Generation stopped.',
      attachFiles: 'Attach files', attachments: 'Attachments', removeAttachment: 'Remove attachment',
      voiceInput: 'Dictate', voiceListening: 'Listening… click to stop',
      voiceUnavailable: 'Voice input is not available in this environment.',
      voiceError: 'Voice input failed. Try again.',
      voiceMicDenied: 'Microphone access is off. Turn on “Let desktop apps access your microphone” in Settings → Privacy & security → Microphone.',
      voiceSpeechConsent: 'Windows speech recognition is blocked. Turn on “Use your voice for online speech recognition” in Settings → Privacy & security → Speech, then try again.',
      voiceMicDeniedMac: 'Microphone access is off. Turn on Muxi in System Settings → Privacy & Security → Microphone, then try again.',
      voiceSpeechConsentMac: 'Speech recognition is blocked. Turn on Muxi in System Settings → Privacy & Security → Speech Recognition, then try again.',
      voiceNoMic: 'No microphone was found.',
      voiceLangUnsupported: 'Windows does not have speech recognition for this language. Add it under Settings → Time & language → Language & region.',
      voiceLangUnsupportedMac: 'macOS does not provide speech recognition for this language. Add it under System Settings → General → Language & Region.',
      voiceNoSpeech: 'Didn’t catch that. Try again.',
      voiceLanguage: 'Voice input language', voiceLanguageAuto: 'System default',
      voiceLanguageNote: 'The language you speak when using the microphone button.',
      expandComposer: 'Expand input', collapseComposer: 'Collapse input',
      readAloud: 'Read the last reply aloud', readAloudStop: 'Stop reading',
      readAloudUnavailable: 'Read aloud is not available in this environment.',
      nothingToRead: 'There is no reply to read yet.',
      attachHint: 'Paste screenshots or attach images, PDFs and text files',
      fileMentions: 'File mentions', mentionNoMatches: 'No matching files',
      attachmentLimit: 'You can attach up to {n} files per message.',
      attachmentTooLarge: '{name} is too large (max {size}).',
      attachmentUnsupported: 'Unsupported file: {name}. Attach images, PDFs or text files.',
      attachmentFailed: 'Could not attach {name}.',
      attachmentPickerFailed: 'Unable to open the file picker.',
      aiMode: 'AI mode', modeAuto: 'Auto', modePlan: 'Plan', modeManual: 'Manual',
      aiModel: 'AI model', modelDefault: 'CC Switch default', modelDefaultWith: 'Default · {model}',
      modeAutoTitle: 'Auto mode: act directly without asking for confirmation.',
      modePlanTitle: 'Plan mode: outline a plan only; no file changes.',
      modeManualTitle: 'Manual mode: confirm each step before continuing.',
      modeAutoHint: 'Acts directly', modePlanHint: 'Plan only', modeManualHint: 'Confirm each step',
      modeShortcut: 'Shift+Tab switches mode',
      appMode: 'Workspace mode', appModeTitle: 'Workspace mode: Chat = conversation only; Agent = chat that can run tasks; Programmer = full IDE.',
      appModeChat: 'Chat', appModeAgent: 'Agent', appModeProgrammer: 'Programmer',
      compacting: 'Compressing earlier messages…',
      compacted: 'Earlier messages were compressed into a summary.',
      compactionFailed: 'Compression failed; continuing with the full history.',
      thinking: 'Thinking…',
      toolApprove: 'Allow', toolDeny: 'Deny', toolRunning: 'Running…', toolWaiting: 'Needs approval',
      approvalTitle: 'Approval needed', approvalLater: 'Later',
      approvalHint: 'Muxi is in the background, so its taskbar button is flashing. Choose whether this tool may run:',
      toolDone: 'Done', toolFailed: 'Failed', toolDenied: 'Denied', toolOutput: 'Output',
      viewSummary: 'Show summary',
      copyCode: 'Copy', codeCopied: 'Code copied',
      copyLink: 'Copy link', linkCopied: 'Link copied',
      workedFor: 'Worked for {duration} · done {time}',
      liveMetrics: '({duration} · ↓ {tokens} tokens)', liveDuration: '({duration})',
      disclaimer: 'AI-generated content may be inaccurate; verify important information.',
      searchPlaceholder: 'Search workspace files...', searchResults: 'File search results',
      selectHint: '↑↓ / Ctrl J K to select', openHint: '↵ to open',
      historyTitle: 'Rewind', historyHint: 'Choose a checkpoint to restore an earlier state.',
      close: 'Close', restoreFiles: 'Restore files', restoreConversation: 'Restore conversation',
      cancel: 'Cancel', restoreCheckpoint: 'Restore checkpoint',
      settings: 'Settings', settingsTitle: 'Settings', settingsHint: 'Choose the language, your avatar and how the agent behaves.',
      settingsGeneral: 'General', settingsGeneralHint: 'Language, terminal and display preferences.',
      settingsAppearance: 'Appearance', settingsAppearanceHint: 'Choose the avatar shown beside your messages.',
      startupAnimation: 'Startup animation', startupAnimationHint: 'Play the futuristic boot sequence every time the app starts.',
      bootLoading: 'INITIALIZING CORE', bootWorkspace: 'MOUNTING WORKSPACE', bootCore: 'LINKING AI CORE', bootReady: 'SYSTEM READY',
      settingsAgents: 'Agents', settingsAgentsHint: 'Name the assistant, set its instructions and pick its model route.',
      language: 'Language', languageNote: 'The interface language changes immediately.', avatar: 'Avatar', avatarHint: 'Shown next to your messages.', avatarDefault: 'You', done: 'Done',
      openTerminal: 'Toggle terminal', terminalSetting: 'Default shell',
      terminalSettingNote: 'New terminal tabs open with this shell in the current project folder.',
      terminalPwsh: 'PowerShell 7', terminalCmd: 'Command Prompt', terminalPowerShell: 'Windows PowerShell', terminalUbuntu: 'Ubuntu (WSL)',
      terminalOpenFailed: 'Unable to start the terminal.',
      terminalNewTab: 'New terminal', terminalClose: 'Close terminal panel',
      terminalPanel: 'Terminal', terminals: 'Terminals',
      terminalProcessExited: 'Process exited', terminalUnavailable: 'Terminal is unavailable.', terminalTitle: 'Terminal',
      resizeTerminal: 'Resize terminal', resizeTerminalHint: 'Drag to resize; arrow keys adjust; double-click resets',
      sourceControl: 'Source Control', sourceControlToggle: 'Toggle source control',
      changes: 'Changes', graph: 'Graph', auto: 'Auto', commit: 'Commit',
      graphAuto: 'Auto', graphAll: 'All branches', graphRange: 'Commit range',
      stagedChanges: 'Staged Changes',
      scmOpenFile: 'Open file', scmStage: 'Stage changes', scmUnstage: 'Unstage changes', scmDiscard: 'Discard changes',
      scmDiscardConfirm: 'Discard changes in "{path}"? Untracked files will be deleted. This cannot be undone.',
      scmRollback: 'Roll back to Unversioned Files',
      scmRollbackConfirm: 'Roll back "{path}" to Unversioned Files? The file stays on disk but is no longer tracked by Git.',
      noStagedChanges: 'Stage changes before committing.',
      expandScm: 'Open in new window', collapseScm: 'Exit full screen',
      stashChanges: 'Stash changes', stashConfirm: 'Stash all changes in this project, including untracked files?',
      stashDone: 'Changes stashed',
      newFileAction: 'New file', newFilePrompt: 'New file path (relative to the project)',
      discardAll: 'Discard all changes', discardAllConfirm: 'Discard every change in this project? Untracked files will be deleted. This cannot be undone.',
      stageAll: 'Stage all changes', unstageAll: 'Unstage all changes',
      openInEditor: 'Open in editor',
      diffStaged: 'Staged', diffWorking: 'Working tree',
      diffEmpty: 'Select a file to view its git diff.', diffNone: 'No diff to show for this file.',
      diffBinary: 'Binary file preview is not available.', diffFailed: 'Unable to load the diff.',
      diffTruncated: 'Diff truncated to the first 2 MB.',
      noUnversioned: 'No unversioned files.',
      amend: 'Amend', unversionedFiles: 'Unversioned Files', filesCount: '{count} files', fileCountOne: '{count} file',
      includeFile: 'Include in commit',
      diffTab: 'Commit: {path}',
      sideBySide: 'Side-by-side', unified: 'Unified', switchView: 'Switch diff view',
      prevDiff: 'Previous difference', nextDiff: 'Next difference',
      differences: '{count} differences', differenceOne: '{count} difference', workingTree: 'Working tree',
      zoomIn: 'Zoom in', zoomOut: 'Zoom out',
      revertAction: 'Revert', revertBlock: 'Revert change',
      revertBlockConfirm: 'Revert this change in {path}?', revertBlockDone: 'Change reverted',
      commitNothingSelected: 'Select at least one file to commit.',
      commitAmended: 'Commit amended',
      commitPlaceholder: 'Message (Ctrl+Enter to commit)',
      commitMessage: 'Message (Ctrl+Enter to commit on "{branch}")',
      commitRequired: 'Write a commit message first.',
      commitDone: 'Changes committed', commitFailed: 'Commit failed',
      noChanges: 'No changes in the working tree.',
      noCommits: 'No commits yet.',
      scmNoRepo: 'This project is not inside a Git repository.',
      refresh: 'Refresh', changedFiles: '{count} changed files',
      linesAdded: '{count} lines added', linesDeleted: '{count} lines deleted',
      agent: 'Agent', agentHint: 'Name and behaviour of the assistant.',
      agentName: 'Name', agentNamePlaceholder: 'AI Assistant',
      agentInstructions: 'Custom instructions',
      agentInstructionsPlaceholder: 'For example: always answer in Chinese, be concise, prefer Rust examples.',
      agentRoute: 'Model route',
      agentRoutes: 'Routes', agentRoutesHint: 'Add providers and choose the one this agent uses.',
      routeAdd: 'Add route', routeEdit: 'Edit', routeDelete: 'Delete',
      routeName: 'Name', routeNamePlaceholder: 'Vendor or router name',
      routeUrl: 'Request URL', routeUrlPlaceholder: 'https://api.vendor.com',
      routeUrlHint: 'Base URL; /v1/messages is added automatically.',
      routeApiKey: 'API key', routeApiKeyPlaceholder: 'Paste the provider API key',
      routeKeyHint: 'Stored locally and sent only to this provider. Leave blank when editing to keep the saved key.',
      routeModel: 'Model name', routeModelPlaceholder: 'model-name',
      routeAuth: 'Auth header', routeAuthBearer: 'Authorization: Bearer', routeAuthApiKey: 'x-api-key',
      routeSave: 'Save route', routeSaved: 'Route saved', routeDeleted: 'Route deleted',
      routeAddTitle: 'Add route', routeEditTitle: 'Edit route',
      routeDeleteConfirm: 'Delete the route "{name}"? Its saved API key will be removed too.',
      routeDefaultDetail: 'Uses the Muxi configuration',
      routeCCSwitchBadge: 'CC Switch', routeCustomBadge: 'Custom',
      routeSelectHint: 'Use this route', routeKeyKept: 'Leave blank to keep the saved key',
      routeFieldsRequired: 'Name, request URL, model name and, for a new route, an API key are required.',
      routeError: 'Could not save the route',
      agentNote: 'Applied to every project on this computer.',
      cannotConnectTauri: 'Cannot connect to Tauri. Open this page in the desktop app.',
      discardChanges: 'This file has unsaved changes. Discard them?',
      waitSwitchWorkspace: 'Wait for the current request to finish before switching workspaces.',
      waitAddWorkspace: 'Wait for the current request to finish before adding a workspace.',
      waitRewind: 'Wait for the current request to finish before rewinding.',
      cannotOpenDialog: 'Unable to open the native folder picker.',
      loadingFiles: 'Loading files...', noFilesFound: 'No files found',
      noProvider: 'No provider configured', noModel: 'No model configured',
      connectFailed: 'Connection failed', checkConfig: 'Check the app configuration',
      you: 'You', requestFailed: 'Request failed',
      noCheckpoints: 'No checkpoints available', untitledCheckpoint: 'Untitled checkpoint',
      rewindToBeforeMessage: 'Rewind to before this message',
      noCheckpointForMessage: 'No checkpoint is available for this message. Recent checkpoints are kept per project.',
      rewoundToMessage: 'Rewound to before this message.',
      copyReply: 'Copy',
      replyCopied: 'Copied reply',
      askWithReply: 'Use as AI prompt',
      regenerateReply: 'Regenerate answer',
      regenerateConfirm: 'Regenerate this answer? It and every later message in the conversation will be removed.',
      waitRegenerate: 'Wait for the current request to finish before regenerating.',
      noAnswerForMessage: 'This message has no answer to regenerate.',
      checkpointFiles: '{n} files · {files}',
      chooseRestore: 'Select what to restore.',
      forceQuitHint: 'Unsaved changes. Use :q! to close anyway.',
      unknownCommand: 'Unknown command: {command}',
      cannotListen: 'Cannot listen for Tauri events. Open this page in the desktop app.',
      fileSeparator: ', ',
      settingsSkills: 'Skills', settingsSkillsHint: 'Reusable instruction packs stored in .muxi/skills.',
      settingsMcp: 'MCP', settingsMcpHint: 'External tool servers offered to the agent.',
      skillNew: 'New skill', refreshList: 'Refresh', skillName: 'Name', skillDescription: 'Description',
      skillCreate: 'Create skill', skillCreated: 'Skill created',
      skillNone: 'No skills installed yet. Create one or add a .muxi/skills/<name>/SKILL.md file.',
      skillSourceProject: 'Project', skillSourceGlobal: 'Global', skillOpen: 'Edit', skillReveal: 'Show folder',
      skillError: 'Cannot create the skill', skillMentions: 'Skills',
      skillsNote: 'A project skill overrides a global one with the same name. Type / in the composer to run a skill explicitly.',
      mcpAdd: 'Add server', mcpEditTitle: 'Edit server', mcpName: 'Name', mcpTransport: 'Transport',
      mcpCommand: 'Command', mcpCommandHint: 'Executable started as a child process in the current project folder.',
      mcpArgs: 'Arguments', mcpArgsHint: 'Space separated; quote arguments that contain spaces.',
      mcpEnv: 'Environment', mcpEnvHint: 'KEY=value pairs separated by commas or new lines. Leave a value blank to keep the saved secret.',
      mcpUrl: 'URL', mcpEnabled: 'Enabled', mcpSave: 'Save server', mcpSaved: 'MCP server saved',
      mcpDelete: 'Delete', mcpDeleteConfirm: 'Delete MCP server "{name}"?', mcpDeleted: 'MCP server deleted',
      mcpConnect: 'Connect', mcpDisconnect: 'Disconnect', mcpToolsLabel: 'Tools', mcpNoTools: 'This server reports no tools.',
      mcpStatusConnected: 'Connected', mcpStatusConnecting: 'Connecting', mcpStatusFailed: 'Failed',
      mcpStatusDisconnected: 'Disconnected', mcpStatusDisabled: 'Disabled',
      mcpNoServers: 'No MCP servers yet. Add one to give the agent extra tools.',
      mcpFieldsRequired: 'Name and command are required.', mcpToolCount: '{n} tools',
      mcpNote: 'Servers run as local processes under your account. Their tools still need approval in Manual mode.',
      mcpBadge: 'MCP', skillBadge: 'Skill'
    },
    zh: {
      workspaces: '工作区', addWorkspace: '添加工作区', workspaceList: '工作区列表',
      files: '文件', refreshFiles: '刷新文件', fileTree: '文件树',
      newWorkspace: '新建工作区', workspaceName: '工作区名称',
      workspaceNamePlaceholder: '例如：muxi 产品',
      newWorkspaceHint: '先给工作区起名，再在其下添加项目文件夹。',
      createWorkspace: '创建工作区', addProject: '添加项目', removeProject: '移除项目',
      deleteWorkspace: '删除工作区', noProjects: '还没有项目，点击添加项目文件夹。',
      switchProject: '切换项目', projectChanged: '项目已切换', projectAdded: '已添加项目',
      projectRemoved: '已移除项目', projectExists: '该项目已在此工作区中。',
      workspaceCreated: '已创建工作区', workspaceDeleted: '已删除工作区', noProject: '没有项目',
      waitProject: '请等待当前请求结束后再切换项目。',
      confirmDeleteWorkspace: '删除工作区“{name}”？磁盘上的文件不会被删除。',
      confirmRemoveProject: '从该工作区移除项目“{name}”？磁盘上的文件不会被删除。',
      copyRelativePath: '复制相对路径',
      copyAbsolutePath: '复制绝对路径',
      revealInFolder: '打开所在位置',
      relativePathCopied: '已复制相对路径',
      absolutePathCopied: '已复制绝对路径',
      gitBranch: 'Git 分支',
      switchBranch: '切换分支',
      noGitRepo: '不是 Git 仓库',
      tokenInput: '输入 token',
      tokenOutput: '输出 token',
      tokenInputTitle: '输入 token：{count}',
      tokenOutputTitle: '输出 token：{count}',
      tokenUsage: 'Token 总用量：输入 {input}，输出 {output}',
      noWorkspace: '没有工作区',
      noBranches: '没有本地分支',
      branchSwitched: '已切换到分支 {branch}',
      resizePanels: '调整编辑器与助手面板宽度',
      resizePanelsHint: '拖拽调整宽度；方向键微调；双击重置',
      resizeSidebar: '调整侧边栏宽度',
      resizeSidebarHint: '拖拽调整侧边栏宽度；方向键微调；双击重置',
      hideSidebar: '隐藏侧边栏 (Ctrl B)', showSidebar: '显示侧边栏 (Ctrl B)',
      resizeCommitPanel: '调整提交面板宽度',
      resizeCommitPanelHint: '拖拽调整提交列表与差异视图的宽度；双击重置',
      collapseEditor: '折叠编辑器', showEditor: '显示编辑器',
      collapseChat: '折叠 AI 助手', showChat: '显示 AI 助手',
      searchFiles: '搜索文件', connecting: '正在连接', preparingWorkspace: '准备工作区',
      workspace: '工作区', getStarted: '开始使用', rewind: '回溯', saveFile: '保存文件',
      editor: '文件编辑器', editorTitleInitial: '你的工作空间', editorPathInitial: '选择一个文件，开始创作。',
      ready: '准备就绪', unsavedShort: '未保存', saved: '已保存', noFileOpen: '没有打开的文件', hasUnsaved: '有未保存的更改',
      readOnly: '只读', imagePreview: '图片预览', databasePreview: '数据库预览',
      spreadsheetPreview: '表格预览', documentPreview: '文档预览',
      previewFit: '适应窗口', previewActual: '100%', dbReadOnly: '只读', dbTables: '数据表',
      worksheets: '工作表', openExternally: '用默认应用打开',
      openWithDefault: '用默认应用打开',
      sheetTabCount: '共 {count} 个工作表 · {size}', sheetEmpty: '这个工作簿没有工作表。',
      sheetRows: '显示 {shown} / {total} 行 · {columns} 列',
      sheetRowsAll: '共 {total} 行 × {columns} 列', sheetNoRows: '这个工作表没有数据。',
      docStats: '共 {count} 个内容块 · {size}', docEmpty: '这个文档没有可显示的内容。',
      docTruncated: '文档较大，预览已截断。',
      dbTableCount: '{count} 张表 · {size}', dbEmpty: '这个数据库里没有数据表。',
      dbView: '视图', dbTableKind: '数据表',
      dbRows: '显示 {shown} / {total} 行', dbRowsAll: '共 {total} 行', dbNoRows: '这张表没有数据。',
      startIdea: '从一个想法开始', startIdeaHint: '打开文件编辑代码，或在右侧与 AI 一起探索。',
      findFiles: '查找文件', fileContent: '文件内容', completionSuggestions: '补全建议',
      vimCommand: 'Vim 命令', plainText: 'PLAIN TEXT',
      formatCode: '格式化代码', formatDone: '代码已格式化', formatNoChange: '代码已是格式化状态',
      formatUnsupported: '暂不支持格式化该类型的文件。', formatFailed: '格式化失败。',
      chat: '聊天', aiAssistant: 'AI 助手', aiAssistantSub: '随时为你提供帮助',
      welcomeTitle: '你好，有什么可以帮你？', welcomeHint: '提出问题、探索代码，或一起构建新的想法。',
      inputMessage: '输入消息', promptPlaceholder: '提问、创作或开始任务。输入 @ 可附加项目文件。',
      sendHint: 'Enter 发送 · Shift + Enter 换行', sendMessage: '发送消息',
      stopGenerating: '停止生成', generationStopped: '已停止生成。',
      attachFiles: '添加附件', attachments: '附件', removeAttachment: '移除附件',
      voiceInput: '语音输入', voiceListening: '正在聆听… 点击停止',
      voiceUnavailable: '当前环境不支持语音输入。',
      voiceError: '语音输入失败，请重试。',
      voiceMicDenied: '麦克风权限被关闭。请在“设置 → 隐私和安全性 → 麦克风”中允许桌面应用访问麦克风。',
      voiceSpeechConsent: 'Windows 语音识别被拒绝。请在“设置 → 隐私和安全性 → 语音”中开启“使用联机语音识别”后重试。',
      voiceMicDeniedMac: '麦克风权限被关闭。请在“系统设置 → 隐私与安全性 → 麦克风”中允许 Muxi 后重试。',
      voiceSpeechConsentMac: '语音识别被拒绝。请在“系统设置 → 隐私与安全性 → 语音识别”中允许 Muxi 后重试。',
      voiceNoMic: '未检测到可用的麦克风。',
      voiceLangUnsupported: 'Windows 未安装该语言的语音识别组件，请在“设置 → 时间和语言 → 语言和区域”中添加。',
      voiceLangUnsupportedMac: 'macOS 没有该语言的语音识别支持，请在“系统设置 → 通用 → 语言与地区”中添加。',
      voiceNoSpeech: '没有听清，请重试。',
      voiceLanguage: '语音输入语言', voiceLanguageAuto: '跟随系统',
      voiceLanguageNote: '点击麦克风按钮时识别的语言。',
      expandComposer: '展开输入框', collapseComposer: '收起输入框',
      readAloud: '朗读最近回复', readAloudStop: '停止朗读',
      readAloudUnavailable: '当前环境不支持朗读。',
      nothingToRead: '暂时没有可朗读的回复。',
      attachHint: '可粘贴截图，或添加图片、PDF 和文本文件',
      fileMentions: '文件引用', mentionNoMatches: '没有匹配的文件',
      attachmentLimit: '每条消息最多添加 {n} 个附件。',
      attachmentTooLarge: '{name} 太大（上限 {size}）。',
      attachmentUnsupported: '不支持的文件：{name}。请添加图片、PDF 或文本文件。',
      attachmentFailed: '无法添加 {name}。',
      attachmentPickerFailed: '无法打开文件选择器。',
      aiMode: 'AI 模式', modeAuto: '自动', modePlan: '计划', modeManual: '手动',
      aiModel: '模型', modelDefault: 'CC Switch 默认', modelDefaultWith: '默认 · {model}',
      modeAutoTitle: '自动模式：直接执行，不逐项确认。',
      modePlanTitle: '计划模式：只给出执行计划，不修改文件。',
      modeManualTitle: '手动模式：每一步都先确认再继续。',
      modeAutoHint: '直接执行', modePlanHint: '只给计划', modeManualHint: '逐步确认',
      modeShortcut: 'Shift+Tab 切换模式',
      appMode: '工作模式', appModeTitle: '工作模式：聊天=仅对话问答；智能体=对话并执行任务；程序员=完整 IDE。',
      appModeChat: '聊天', appModeAgent: '智能体', appModeProgrammer: '程序员',
      compacting: '正在压缩较早的对话…',
      compacted: '较早的对话已压缩为摘要。',
      compactionFailed: '压缩失败，继续使用完整历史。',
      thinking: '正在思考…',
      toolApprove: '允许', toolDeny: '拒绝', toolRunning: '运行中…', toolWaiting: '待确认',
      approvalTitle: '需要确认执行', approvalLater: '稍后处理',
      approvalHint: 'Muxi 不在前台，任务栏图标已闪烁。请确认是否执行该操作：',
      toolDone: '完成', toolFailed: '失败', toolDenied: '已拒绝', toolOutput: '输出',
      viewSummary: '查看摘要',
      copyCode: '复制', codeCopied: '已复制代码',
      copyLink: '复制链接', linkCopied: '已复制链接',
      workedFor: '工作 {duration} · 完成于 {time}',
      liveMetrics: '（{duration} · ↓ {tokens} tokens）', liveDuration: '（{duration}）',
      disclaimer: 'AI 生成的内容可能存在错误，请核实重要信息。',
      searchPlaceholder: '搜索工作区文件...', searchResults: '文件搜索结果',
      selectHint: '↑↓ / Ctrl J K 选择', openHint: '↵ 打开',
      historyTitle: '回溯', historyHint: '选择一个检查点，恢复之前的状态。',
      close: '关闭', restoreFiles: '恢复文件', restoreConversation: '恢复对话',
      cancel: '取消', restoreCheckpoint: '恢复检查点',
      settings: '设置', settingsTitle: '设置', settingsHint: '选择界面语言、头像和 agent 的行为。',
      settingsGeneral: '通用', settingsGeneralHint: '语言、终端与显示偏好。',
      settingsAppearance: '外观', settingsAppearanceHint: '选择显示在消息旁的头像。',
      startupAnimation: '启动动画', startupAnimationHint: '每次启动应用时播放科技感开场动画。',
      bootLoading: '正在初始化核心', bootWorkspace: '正在挂载工作区', bootCore: '正在连接 AI 核心', bootReady: '系统就绪',
      settingsAgents: 'Agent', settingsAgentsHint: '设置助手名称、自定义指令和模型路由。',
      language: '语言', languageNote: '界面语言会立即切换。', avatar: '头像', avatarHint: '显示在你的对话消息旁。', avatarDefault: '你', done: '完成',
      openTerminal: '打开/关闭终端', terminalSetting: '默认 Shell',
      terminalSettingNote: '新建终端标签会在当前项目目录中使用该 Shell。',
      terminalPwsh: 'PowerShell 7', terminalCmd: '命令提示符', terminalPowerShell: 'Windows PowerShell', terminalUbuntu: 'Ubuntu (WSL)',
      terminalOpenFailed: '无法启动终端。',
      terminalNewTab: '新建终端', terminalClose: '关闭终端面板',
      terminalPanel: '终端', terminals: '终端',
      terminalProcessExited: '进程已退出', terminalUnavailable: '终端组件不可用。', terminalTitle: '终端',
      resizeTerminal: '调整终端高度', resizeTerminalHint: '拖拽调整高度；方向键微调；双击重置',
      sourceControl: '源代码管理', sourceControlToggle: '切换源代码管理',
      changes: '更改', graph: '提交图', auto: '自动', commit: '提交',
      graphAuto: '自动', graphAll: '全部分支', graphRange: '提交范围',
      stagedChanges: '已暂存的更改',
      scmOpenFile: '打开文件', scmStage: '暂存更改', scmUnstage: '取消暂存', scmDiscard: '放弃更改',
      scmDiscardConfirm: '确定放弃“{path}”的更改吗？未跟踪文件会被删除，此操作不可撤销。',
      scmRollback: '回退为未跟踪文件',
      scmRollbackConfirm: '将“{path}”退回 Unversioned Files？文件保留在磁盘上，但不再被 Git 跟踪。',
      noStagedChanges: '请先把更改暂存再提交。',
      expandScm: '在新窗口打开', collapseScm: '退出全屏',
      stashChanges: '收进 Stash', stashConfirm: '把这个项目的所有更改（含未跟踪文件）收进 Stash？',
      stashDone: '已收进 Stash',
      newFileAction: '新建文件', newFilePrompt: '新文件路径（相对项目根目录）',
      discardAll: '放弃全部更改', discardAllConfirm: '放弃这个项目的全部更改？未跟踪文件会被删除，此操作不可撤销。',
      stageAll: '暂存全部更改', unstageAll: '取消暂存全部',
      openInEditor: '在编辑器中打开',
      diffStaged: '已暂存', diffWorking: '工作区',
      diffEmpty: '选择左侧文件查看 git diff。', diffNone: '该文件没有可显示的 diff。',
      diffBinary: '二进制文件无法预览。', diffFailed: '无法加载 diff。',
      diffTruncated: 'diff 已截断为前 2 MB。',
      noUnversioned: '没有未跟踪文件。',
      amend: '修订上次提交', unversionedFiles: '未跟踪文件', filesCount: '{count} 个文件', fileCountOne: '{count} 个文件',
      includeFile: '包含在提交中',
      diffTab: '提交：{path}',
      sideBySide: '并排', unified: '统一', switchView: '切换 diff 视图',
      prevDiff: '上一处差异', nextDiff: '下一处差异',
      differences: '{count} 处差异', differenceOne: '{count} 处差异', workingTree: '工作区',
      zoomIn: '放大', zoomOut: '缩小',
      revertAction: '还原', revertBlock: '还原此更改',
      revertBlockConfirm: '要还原 {path} 中的这处更改吗？', revertBlockDone: '已还原该更改',
      commitNothingSelected: '请至少勾选一个文件再提交。',
      commitAmended: '已修订提交',
      commitPlaceholder: '提交信息（Ctrl+Enter 提交）',
      commitMessage: '提交信息（Ctrl+Enter 提交到“{branch}”）',
      commitRequired: '请先填写提交信息。',
      commitDone: '已提交更改', commitFailed: '提交失败',
      noChanges: '工作区没有更改。',
      noCommits: '还没有提交记录。',
      scmNoRepo: '此项目不在 Git 仓库中。',
      refresh: '刷新', changedFiles: '共 {count} 个文件有更改',
      linesAdded: '新增 {count} 行', linesDeleted: '删除 {count} 行',
      agent: 'Agent', agentHint: '助手的名称和说话方式。',
      agentName: '名称', agentNamePlaceholder: 'AI 助手',
      agentInstructions: '自定义指令',
      agentInstructionsPlaceholder: '例如：始终用中文回答，回答简洁，优先给出 Rust 示例。',
      agentRoute: '模型路由',
      agentRoutes: '路由', agentRoutesHint: '添加供应商，并选择该 agent 使用哪一条。',
      routeAdd: '添加路由', routeEdit: '编辑', routeDelete: '删除',
      routeName: '名称', routeNamePlaceholder: '供应商或路由名称',
      routeUrl: '请求地址', routeUrlPlaceholder: 'https://api.vendor.com',
      routeUrlHint: '填写基础地址，发送请求时会自动追加 /v1/messages。',
      routeApiKey: 'API Key', routeApiKeyPlaceholder: '粘贴供应商的 API Key',
      routeKeyHint: '保存在本机，只会发送给该供应商；编辑时留空表示沿用已保存的 Key。',
      routeModel: '模型名称', routeModelPlaceholder: 'model-name',
      routeAuth: '鉴权方式', routeAuthBearer: 'Authorization: Bearer', routeAuthApiKey: 'x-api-key',
      routeSave: '保存路由', routeSaved: '路由已保存', routeDeleted: '路由已删除',
      routeAddTitle: '添加路由', routeEditTitle: '编辑路由',
      routeDeleteConfirm: '删除路由「{name}」？已保存的 API Key 也会一并删除。',
      routeDefaultDetail: '使用 Muxi 当前配置',
      routeCCSwitchBadge: 'CC Switch', routeCustomBadge: '自定义',
      routeSelectHint: '使用此路由', routeKeyKept: '留空则沿用已保存的 Key',
      routeFieldsRequired: '名称、请求地址、模型名称以及新路由的 API Key 都不能为空。',
      routeError: '保存路由失败',
      agentNote: '对这台电脑上的所有项目生效。',
      cannotConnectTauri: '无法连接 Tauri，请在桌面应用中打开。',
      discardChanges: '当前文件有未保存的更改，确定放弃吗？',
      waitSwitchWorkspace: '请等待当前请求完成后再切换工作区。',
      waitAddWorkspace: '请等待当前请求完成后再添加工作区。',
      waitRewind: '请等待当前请求完成后再回溯。',
      cannotOpenDialog: '无法打开原生目录选择器。',
      loadingFiles: '正在加载文件...', noFilesFound: '没有找到文件',
      noProvider: '未配置提供商', noModel: '未配置模型',
      connectFailed: '连接失败', checkConfig: '请检查应用配置',
      you: '你', requestFailed: '请求失败',
      noCheckpoints: '暂无可用的检查点', untitledCheckpoint: '无标题检查点',
      rewindToBeforeMessage: '回溯到此消息发送之前',
      noCheckpointForMessage: '该消息没有可用的检查点，最近检查点按项目保留。',
      rewoundToMessage: '已回溯到此消息发送之前。',
      copyReply: '复制',
      replyCopied: '已复制回答',
      askWithReply: '作为 AI 提问',
      regenerateReply: '重新生成回答',
      regenerateConfirm: '重新生成这条回答？该回答及其之后的所有消息都会被移除。',
      waitRegenerate: '请等待当前请求完成后再重新生成。',
      noAnswerForMessage: '这条消息还没有可重新生成的回答。',
      checkpointFiles: '{n} 个文件 · {files}',
      chooseRestore: '请选择要恢复的内容。',
      forceQuitHint: '有未保存的更改，使用 :q! 强制关闭',
      unknownCommand: '未知命令：{command}',
      cannotListen: '无法监听 Tauri 事件，请在桌面应用中打开。',
      fileSeparator: '、',
      settingsSkills: '技能', settingsSkillsHint: '存放在 .muxi/skills 里的可复用指令包。',
      settingsMcp: 'MCP', settingsMcpHint: '提供给 AI 的外部工具服务器。',
      skillNew: '新建技能', refreshList: '刷新', skillName: '名称', skillDescription: '描述',
      skillCreate: '创建技能', skillCreated: '技能已创建',
      skillNone: '还没有技能。可以新建，或添加 .muxi/skills/<名称>/SKILL.md 文件。',
      skillSourceProject: '项目', skillSourceGlobal: '全局', skillOpen: '编辑', skillReveal: '打开目录',
      skillError: '无法创建技能', skillMentions: '技能',
      skillsNote: '同名时项目技能优先于全局技能。在输入框输入 / 可以显式调用技能。',
      mcpAdd: '添加服务器', mcpEditTitle: '编辑服务器', mcpName: '名称', mcpTransport: '传输方式',
      mcpCommand: '命令', mcpCommandHint: '在当前项目目录下作为子进程启动的可执行文件。',
      mcpArgs: '参数', mcpArgsHint: '以空格分隔；含空格的参数请加引号。',
      mcpEnv: '环境变量', mcpEnvHint: 'KEY=value，用逗号或换行分隔；值留空表示保留已保存的密钥。',
      mcpUrl: '地址', mcpEnabled: '启用', mcpSave: '保存服务器', mcpSaved: 'MCP 服务器已保存',
      mcpDelete: '删除', mcpDeleteConfirm: '删除 MCP 服务器“{name}”？', mcpDeleted: 'MCP 服务器已删除',
      mcpConnect: '连接', mcpDisconnect: '断开', mcpToolsLabel: '工具', mcpNoTools: '该服务器没有提供工具。',
      mcpStatusConnected: '已连接', mcpStatusConnecting: '连接中', mcpStatusFailed: '连接失败',
      mcpStatusDisconnected: '未连接', mcpStatusDisabled: '已停用',
      mcpNoServers: '还没有 MCP 服务器。添加后即可为 AI 提供额外工具。',
      mcpFieldsRequired: '名称和命令为必填项。', mcpToolCount: '{n} 个工具',
      mcpNote: '服务器以你的账户身份在本机运行；手动模式下调用其工具仍需确认。',
      mcpBadge: 'MCP', skillBadge: '技能'
    }
  };
  const LANGUAGE_KEY = 'muxi.language';
  let language = 'en';
  function t(key, params) {
    const table = STRINGS[language] || STRINGS.en;
    let text = table[key] ?? STRINGS.en[key] ?? key;
    if (params) text = text.replace(/\{(\w+)\}/g, (match, name) => (params[name] ?? match));
    return text;
  }
  function savedLanguage() {
    try { const value = localStorage.getItem(LANGUAGE_KEY); if (value === 'en' || value === 'zh') return value; } catch {}
    return 'en';
  }
  function setLanguage(next) {
    language = next === 'zh' ? 'zh' : 'en';
    try { localStorage.setItem(LANGUAGE_KEY, language); } catch {}
    applyLanguage();
  }
  // Speech recognition language, independent from the interface language.
  // Auto follows the system locale so Chinese speech works out of the box on
  // Chinese Windows even when the UI is in English.
  const VOICE_LANGUAGE_KEY = 'muxi.voiceLanguage';
  function savedVoiceLanguage() {
    try { const value = localStorage.getItem(VOICE_LANGUAGE_KEY); if (value === 'auto' || value === 'en' || value === 'zh') return value; } catch {}
    return 'auto';
  }
  function setVoiceLanguage(next) {
    const value = next === 'en' || next === 'zh' ? next : 'auto';
    try { localStorage.setItem(VOICE_LANGUAGE_KEY, value); } catch {}
    $('setting-voice-language').value = value;
  }
  function voiceLanguage() {
    const choice = savedVoiceLanguage();
    if (choice === 'en' || choice === 'zh') return choice;
    const system = String(navigator.language || document.documentElement.lang || 'en').toLowerCase();
    return system.startsWith('zh') ? 'zh' : 'en';
  }
  // --- Avatar ---------------------------------------------------------------
  const AVATAR_KEY = 'muxi.avatar';
  const AVATARS = ['flat', 'line', 'pixel', 'geometric', 'neon', 'duotone', 'paper', 'watercolor', 'cartoon', 'mosaic'];
  function savedAvatar() {
    try { const value = localStorage.getItem(AVATAR_KEY); if (AVATARS.includes(value)) return value; } catch {}
    return '';
  }
  function avatarNode(id = state.avatar) {
    if (!id) return document.createTextNode(t('you'));
    const img = document.createElement('img'); img.src = `avatars/${id}.svg`; img.alt = ''; img.draggable = false; return img;
  }
  function refreshUserAvatars() {
    document.querySelectorAll('#messages .message.user .message-avatar').forEach(node => node.replaceChildren(avatarNode()));
  }
  function renderAvatarPicker() {
    const host = $('avatar-options');
    if (!host) return;
    host.replaceChildren();
    ['', ...AVATARS].forEach((id, index) => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'avatar-option' + (state.avatar === id ? ' selected' : '');
      button.setAttribute('aria-pressed', String(state.avatar === id));
      button.title = id ? `${t('avatar')} ${index}` : t('avatarDefault');
      if (id) {
        const img = avatarNode(id); img.className = 'avatar-option-image'; button.append(img);
      } else {
        const label = document.createElement('span'); label.className = 'avatar-option-default'; label.textContent = t('you'); button.append(label);
      }
      button.addEventListener('click', () => setAvatar(id));
      host.append(button);
    });
  }
  function setAvatar(next) {
    state.avatar = AVATARS.includes(next) ? next : '';
    try {
      if (state.avatar) localStorage.setItem(AVATAR_KEY, state.avatar);
      else localStorage.removeItem(AVATAR_KEY);
    } catch {}
    renderAvatarPicker();
    refreshUserAvatars();
  }
  // --- Agent customization --------------------------------------------------
  const AGENT_NAME_KEY = 'muxi.agentName';
  const AGENT_INSTRUCTIONS_KEY = 'muxi.agentInstructions';
  function savedAgentName() {
    try {
      const value = localStorage.getItem(AGENT_NAME_KEY);
      if (typeof value === 'string') return value.slice(0, 40);
    } catch {}
    return '';
  }
  function savedAgentInstructions() {
    try {
      const value = localStorage.getItem(AGENT_INSTRUCTIONS_KEY);
      if (typeof value === 'string') return value.slice(0, 8000);
    } catch {}
    return '';
  }
  function applyAgentName() {
    const label = $('assistant-name');
    if (label) label.textContent = state.agentName.trim() || t('aiAssistant');
  }
  function syncAgentSettings() {
    const name = $('setting-agent-name');
    if (name) name.value = state.agentName;
    const instructions = $('setting-agent-instructions');
    if (instructions) instructions.value = state.agentInstructions;
  }
  function setAgentName(value) {
    state.agentName = String(value ?? '').slice(0, 40);
    const input = $('setting-agent-name');
    if (input && input.value.length > 40) input.value = state.agentName;
    try {
      if (state.agentName.trim()) localStorage.setItem(AGENT_NAME_KEY, state.agentName);
      else localStorage.removeItem(AGENT_NAME_KEY);
    } catch {}
    applyAgentName();
  }
  function setAgentInstructions(value) {
    state.agentInstructions = String(value ?? '').slice(0, 8000);
    const input = $('setting-agent-instructions');
    if (input && input.value.length > 8000) input.value = state.agentInstructions;
    try {
      if (state.agentInstructions.trim()) localStorage.setItem(AGENT_INSTRUCTIONS_KEY, state.agentInstructions);
      else localStorage.removeItem(AGENT_INSTRUCTIONS_KEY);
    } catch {}
  }
  // --- Custom agent routes --------------------------------------------------
  // Routes are managed in the Rust backend. The webview only ever receives
  // name, base URL, model and auth style; keys stay in the backend and are
  // represented by `hasKey`.
  let editingRouteId = null;
  let editingMcpId = null;
  function isRouteModel(id) {
    return typeof id === 'string' && id.startsWith('route:');
  }
  function routeModelId(route) {
    return `route:${route.id}`;
  }
  function rebuildModelOptions() {
    const custom = state.agentRoutes.map(route => ({ id: routeModelId(route), name: route.name, model: route.model }));
    state.models = [...state.ccModels, ...custom];
  }
  function syncAgentRouteSelection() {
    document.querySelectorAll('#agent-route-list .agent-route-item').forEach(item => {
      const radio = item.querySelector('input[type="radio"]');
      const active = Boolean(radio && radio.value === state.modelChoice);
      if (radio) radio.checked = active;
      item.classList.toggle('selected', active);
    });
  }
  function agentRouteItem(value, title, detail, badge, route) {
    const item = document.createElement('div');
    item.className = 'agent-route-item' + (state.modelChoice === value ? ' selected' : '');
    const radio = document.createElement('input');
    radio.type = 'radio';
    radio.name = 'agent-route';
    radio.value = value;
    radio.id = `agent-route-${value || 'default'}`.replace(/[^\w-]/g, '-');
    radio.checked = state.modelChoice === value;
    radio.setAttribute('aria-label', `${t('routeSelectHint')}: ${title}`);
    radio.addEventListener('change', () => { if (radio.checked) setModelChoice(value); });
    const label = document.createElement('label');
    label.className = 'agent-route-label';
    label.htmlFor = radio.id;
    const name = document.createElement('strong');
    name.textContent = title;
    const small = document.createElement('small');
    small.textContent = detail;
    small.title = detail;
    label.append(name, small);
    const tag = document.createElement('span');
    tag.className = 'agent-route-badge';
    tag.textContent = badge;
    item.append(radio, label, tag);
    if (route) {
      const edit = document.createElement('button');
      edit.type = 'button';
      edit.className = 'agent-route-action';
      edit.textContent = '✎';
      edit.title = t('routeEdit');
      edit.setAttribute('aria-label', `${t('routeEdit')}: ${route.name}`);
      edit.addEventListener('click', () => openRouteForm(route));
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'agent-route-action danger';
      remove.textContent = '×';
      remove.title = t('routeDelete');
      remove.setAttribute('aria-label', `${t('routeDelete')}: ${route.name}`);
      remove.addEventListener('click', () => deleteAgentRoute(route));
      item.append(edit, remove);
    }
    return item;
  }
  function renderAgentRoutes() {
    const host = $('agent-route-list');
    if (!host) return;
    host.replaceChildren();
    const fallback = state.defaultModel && state.defaultModel !== '-'
      ? t('modelDefaultWith', { model: state.defaultModel })
      : t('modelDefault');
    host.append(agentRouteItem('', fallback, t('routeDefaultDetail'), t('routeCCSwitchBadge'), null));
    for (const route of state.agentRoutes) {
      const detail = [route.model, route.baseUrl].filter(Boolean).join(' · ');
      host.append(agentRouteItem(routeModelId(route), route.name, detail, t('routeCustomBadge'), route));
    }
    for (const model of state.ccModels) {
      host.append(agentRouteItem(model.id, modelOptionLabel(model), model.model, t('routeCCSwitchBadge'), null));
    }
    syncAgentRouteSelection();
  }
  function showRouteError(message) {
    const node = $('agent-route-error');
    node.textContent = message || '';
    node.hidden = !message;
  }
  function resetRouteForm(route = null) {
    editingRouteId = route ? route.id : null;
    $('agent-route-form-title').textContent = t(route ? 'routeEditTitle' : 'routeAddTitle');
    $('agent-route-name').value = route?.name || '';
    $('agent-route-url').value = route?.baseUrl || '';
    $('agent-route-model').value = route?.model || '';
    $('agent-route-auth').value = route?.auth === 'api_key' ? 'api_key' : 'bearer';
    const key = $('agent-route-key');
    key.value = '';
    key.placeholder = route ? t('routeKeyKept') : t('routeApiKeyPlaceholder');
    key.required = !route;
    showRouteError('');
    $('agent-route-form').hidden = false;
    $('agent-route-add').hidden = true;
    $('agent-route-name').focus();
    $('agent-route-form').scrollIntoView({ block: 'nearest' });
  }
  function hideRouteForm() {
    editingRouteId = null;
    $('agent-route-form').hidden = true;
    $('agent-route-add').hidden = false;
    showRouteError('');
  }
  function openRouteForm(route = null) {
    resetRouteForm(route);
  }
  function applyAgentRoutes(routes) {
    state.agentRoutes = Array.isArray(routes) ? routes : [];
    rebuildModelOptions();
    renderAgentRoutes();
    renderModelSelect();
    refreshModelLabels();
  }
  async function saveAgentRoute(event) {
    event.preventDefault();
    const name = $('agent-route-name').value.trim();
    const baseUrl = $('agent-route-url').value.trim();
    const model = $('agent-route-model').value.trim();
    const apiKey = $('agent-route-key').value.trim();
    const auth = $('agent-route-auth').value;
    if (!name || !baseUrl || !model || (!editingRouteId && !apiKey)) {
      showRouteError(t('routeFieldsRequired'));
      return;
    }
    showRouteError('');
    const button = $('agent-route-save');
    button.disabled = true;
    try {
      const routes = await invoke('save_agent_route', {
        route: { id: editingRouteId, name, baseUrl, apiKey: apiKey || null, model, auth }
      });
      applyAgentRoutes(routes);
      hideRouteForm();
      notify(t('routeSaved'));
    } catch (error) {
      showRouteError(String(error));
    } finally {
      button.disabled = false;
    }
  }
  async function deleteAgentRoute(route) {
    if (!window.confirm(t('routeDeleteConfirm', { name: route.name }))) return;
    try {
      const routes = await invoke('delete_agent_route', { id: route.id });
      applyAgentRoutes(routes);
      if (editingRouteId === route.id) hideRouteForm();
      notify(t('routeDeleted'));
    } catch (error) {
      notify(error);
    }
  }
  // --- Skills ---------------------------------------------------------------
  function showSkillError(message) {
    const node = $('skill-error');
    node.textContent = message || '';
    node.hidden = !message;
  }
  async function loadSkills() {
    try {
      const skills = await invoke('skills_list');
      state.skills = Array.isArray(skills) ? skills : [];
    } catch (error) {
      state.skills = [];
      if (!state.connectError) console.warn('skills_list failed', error);
    }
    renderSkills();
  }
  function skillItem(skill) {
    const item = document.createElement('div');
    item.className = 'agent-route-item';
    const label = document.createElement('div');
    label.className = 'agent-route-label';
    const name = document.createElement('strong');
    name.textContent = skill.name;
    const detail = document.createElement('small');
    detail.textContent = skill.description || skill.directory;
    detail.title = skill.directory;
    label.append(name, detail);
    const badge = document.createElement('span');
    badge.className = 'agent-route-badge';
    badge.textContent = t(skill.source === 'project' ? 'skillSourceProject' : 'skillSourceGlobal');
    const edit = document.createElement('button');
    edit.type = 'button';
    edit.className = 'agent-route-action';
    edit.textContent = '✎';
    edit.title = t('skillOpen');
    edit.setAttribute('aria-label', `${t('skillOpen')}: ${skill.name}`);
    edit.addEventListener('click', () => invoke('skills_open', { name: skill.name }).catch(notify));
    const reveal = document.createElement('button');
    reveal.type = 'button';
    reveal.className = 'agent-route-action';
    reveal.textContent = '📂';
    reveal.title = t('skillReveal');
    reveal.setAttribute('aria-label', `${t('skillReveal')}: ${skill.name}`);
    reveal.addEventListener('click', () => invoke('skills_reveal', { name: skill.name }).catch(notify));
    item.append(label, badge, edit, reveal);
    return item;
  }
  function renderSkills() {
    const host = $('skills-list');
    if (!host) return;
    host.replaceChildren();
    if (!state.skills.length) {
      const empty = document.createElement('div');
      empty.className = 'empty-result';
      empty.textContent = t('skillNone');
      host.append(empty);
      return;
    }
    for (const skill of state.skills) host.append(skillItem(skill));
  }
  function hideSkillForm() {
    $('skill-form').hidden = true;
    $('skill-form').reset();
    $('skill-new').hidden = false;
    showSkillError('');
  }
  async function createSkill(event) {
    event.preventDefault();
    const name = $('skill-name').value.trim();
    const description = $('skill-description').value.trim();
    if (!name) { showSkillError(t('skillError')); return; }
    showSkillError('');
    const button = $('skill-form').querySelector('button[type="submit"]');
    button.disabled = true;
    try {
      await invoke('skills_create', { name, description });
      hideSkillForm();
      await loadSkills();
      notify(t('skillCreated'));
    } catch (error) {
      showSkillError(String(error));
    } finally {
      button.disabled = false;
    }
  }
  $('skill-new').addEventListener('click', () => {
    $('skill-form').reset();
    showSkillError('');
    $('skill-form').hidden = false;
    $('skill-new').hidden = true;
    $('skill-name').focus();
    $('skill-form').scrollIntoView({ block: 'nearest' });
  });
  $('skill-cancel').addEventListener('click', hideSkillForm);
  $('skill-form').addEventListener('submit', createSkill);
  $('skill-refresh').addEventListener('click', () => { loadSkills(); });
  // --- MCP servers ----------------------------------------------------------
  const MCP_STATUS_KEYS = {
    connected: 'mcpStatusConnected', connecting: 'mcpStatusConnecting', failed: 'mcpStatusFailed',
    disconnected: 'mcpStatusDisconnected', disabled: 'mcpStatusDisabled'
  };
  function mcpStatusText(server) { return t(MCP_STATUS_KEYS[server.status] || 'mcpStatusDisconnected'); }
  function applyMcpServers(servers) {
    state.mcpServers = Array.isArray(servers) ? servers : [];
    renderMcpServers();
  }
  async function loadMcpServers() {
    try { applyMcpServers(await invoke('mcp_servers')); }
    catch (error) { state.mcpServers = []; renderMcpServers(); notify(error); }
  }
  async function showMcpTools(server, item) {
    const next = item.nextElementSibling;
    if (next && next.classList.contains('mcp-tools')) { next.remove(); return; }
    try {
      const tools = await invoke('mcp_tools', { id: server.id });
      const panel = document.createElement('div');
      panel.className = 'mcp-tools';
      if (!Array.isArray(tools) || !tools.length) {
        panel.textContent = t('mcpNoTools');
      } else {
        for (const tool of tools) {
          const row = document.createElement('div');
          row.className = 'mcp-tool';
          const name = document.createElement('code');
          name.textContent = tool.name;
          name.title = tool.name;
          const description = document.createElement('small');
          description.textContent = tool.description;
          description.title = tool.description;
          row.append(name, description);
          panel.append(row);
        }
      }
      item.after(panel);
    } catch (error) { notify(error); }
  }
  function toggleMcpServer(server) {
    const command = server.status === 'connected' || server.status === 'connecting' ? 'mcp_disconnect' : 'mcp_connect';
    invoke(command, { id: server.id }).then(applyMcpServers).catch(notify);
  }
  function mcpItem(server) {
    const item = document.createElement('div');
    item.className = 'agent-route-item mcp-item';
    const dot = document.createElement('span');
    dot.className = `mcp-dot ${server.status}`;
    dot.title = mcpStatusText(server);
    const label = document.createElement('div');
    label.className = 'agent-route-label';
    const name = document.createElement('strong');
    name.textContent = server.name;
    const detail = document.createElement('small');
    const parts = [mcpStatusText(server)];
    if (server.status === 'connected') parts.push(t('mcpToolCount', { n: server.toolCount }));
    const commandLine = server.transport === 'http' ? server.url : [server.command, ...server.args].join(' ');
    if (commandLine) parts.push(commandLine);
    if (server.error) parts.push(server.error);
    detail.textContent = parts.join(' · ');
    detail.title = detail.textContent;
    label.append(name, detail);
    const badge = document.createElement('span');
    badge.className = 'agent-route-badge';
    badge.textContent = server.transport === 'http' ? 'HTTP' : 'stdio';
    item.append(dot, label, badge);
    if (!server.enabled) {
      const disabled = document.createElement('span');
      disabled.className = 'agent-route-badge muted';
      disabled.textContent = t('mcpStatusDisabled');
      item.append(disabled);
    }
    if (server.status === 'connected') {
      const tools = document.createElement('button');
      tools.type = 'button';
      tools.className = 'agent-route-action';
      tools.textContent = '≡';
      tools.title = t('mcpToolsLabel');
      tools.setAttribute('aria-label', `${t('mcpToolsLabel')}: ${server.name}`);
      tools.addEventListener('click', () => showMcpTools(server, item));
      item.append(tools);
    }
    if (server.enabled) {
      const power = document.createElement('button');
      power.type = 'button';
      power.className = 'agent-route-action';
      const active = server.status === 'connected' || server.status === 'connecting';
      power.textContent = active ? '■' : '▶';
      power.title = active ? t('mcpDisconnect') : t('mcpConnect');
      power.setAttribute('aria-label', `${active ? t('mcpDisconnect') : t('mcpConnect')}: ${server.name}`);
      power.disabled = server.status === 'connecting';
      power.addEventListener('click', () => toggleMcpServer(server));
      item.append(power);
    }
    const edit = document.createElement('button');
    edit.type = 'button';
    edit.className = 'agent-route-action';
    edit.textContent = '✎';
    edit.title = t('mcpEditTitle');
    edit.setAttribute('aria-label', `${t('mcpEditTitle')}: ${server.name}`);
    edit.addEventListener('click', () => openMcpForm(server));
    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'agent-route-action danger';
    remove.textContent = '×';
    remove.title = t('mcpDelete');
    remove.setAttribute('aria-label', `${t('mcpDelete')}: ${server.name}`);
    remove.addEventListener('click', () => deleteMcpServer(server));
    item.append(edit, remove);
    return item;
  }
  function renderMcpServers() {
    const host = $('mcp-list');
    if (!host) return;
    host.replaceChildren();
    if (!state.mcpServers.length) {
      const empty = document.createElement('div');
      empty.className = 'empty-result';
      empty.textContent = t('mcpNoServers');
      host.append(empty);
      return;
    }
    for (const server of state.mcpServers) host.append(mcpItem(server));
  }
  function showMcpError(message) {
    const node = $('mcp-error');
    node.textContent = message || '';
    node.hidden = !message;
  }
  function syncMcpTransport() {
    const http = $('mcp-transport').value === 'http';
    $('mcp-command-row').hidden = http;
    $('mcp-args-row').hidden = http;
    $('mcp-env-row').hidden = http;
    $('mcp-url-row').hidden = !http;
    $('mcp-url').required = http;
    $('mcp-command').required = !http;
  }
  function openMcpForm(server = null) {
    editingMcpId = server ? server.id : null;
    $('mcp-id').value = server ? String(server.id) : '';
    $('mcp-form-title').textContent = t(server ? 'mcpEditTitle' : 'mcpAdd');
    $('mcp-name').value = server?.name || '';
    $('mcp-transport').value = server?.transport === 'http' ? 'http' : 'stdio';
    $('mcp-command').value = server?.command || '';
    $('mcp-args').value = (server?.args || []).map(quoteMcpArgument).join(' ');
    $('mcp-env').value = (server?.envKeys || []).map(key => `${key}=`).join(', ');
    $('mcp-url').value = server?.url || '';
    $('mcp-enabled').checked = server ? Boolean(server.enabled) : true;
    showMcpError('');
    $('mcp-form').hidden = false;
    $('mcp-add').hidden = true;
    syncMcpTransport();
    $('mcp-name').focus();
    $('mcp-form').scrollIntoView({ block: 'nearest' });
  }
  function hideMcpForm() {
    editingMcpId = null;
    $('mcp-form').hidden = true;
    $('mcp-form').reset();
    $('mcp-add').hidden = false;
    showMcpError('');
  }
  // Splits on whitespace, keeping quoted arguments together.
  function parseMcpArguments(text) {
    const tokens = String(text || '').match(/"[^"]*"|'[^']*'|\S+/g) || [];
    return tokens.map(token => (/^["']/.test(token) ? token.slice(1, -1) : token));
  }
  function quoteMcpArgument(value) {
    const text = String(value ?? '');
    return /\s/.test(text) ? `"${text.replace(/"/g, '')}"` : text;
  }
  function parseMcpPairs(text) {
    const pairs = {};
    for (const piece of String(text || '').split(/[\n,]+/)) {
      const line = piece.trim();
      if (!line) continue;
      const index = line.indexOf('=');
      const key = index < 0 ? line : line.slice(0, index).trim();
      if (!key) continue;
      pairs[key] = index < 0 ? '' : line.slice(index + 1).trim();
    }
    return pairs;
  }
  async function saveMcpServer(event) {
    event.preventDefault();
    const name = $('mcp-name').value.trim();
    const transport = $('mcp-transport').value;
    const command = $('mcp-command').value.trim();
    const url = $('mcp-url').value.trim();
    if (!name || (transport === 'stdio' ? !command : !url)) { showMcpError(t('mcpFieldsRequired')); return; }
    showMcpError('');
    const args = transport === 'stdio' ? parseMcpArguments($('mcp-args').value) : [];
    if (args.length > 16) { showMcpError(t('mcpFieldsRequired')); return; }
    const env = transport === 'stdio' ? parseMcpPairs($('mcp-env').value) : {};
    const button = $('mcp-form').querySelector('button[type="submit"]');
    button.disabled = true;
    try {
      const servers = await invoke('mcp_save_server', {
        server: {
          id: editingMcpId, name, transport, command,
          args, env, url, enabled: $('mcp-enabled').checked
        }
      });
      applyMcpServers(servers);
      hideMcpForm();
      notify(t('mcpSaved'));
    } catch (error) {
      showMcpError(String(error));
    } finally {
      button.disabled = false;
    }
  }
  async function deleteMcpServer(server) {
    if (!window.confirm(t('mcpDeleteConfirm', { name: server.name }))) return;
    try {
      applyMcpServers(await invoke('mcp_delete_server', { id: server.id }));
      if (editingMcpId === server.id) hideMcpForm();
      notify(t('mcpDeleted'));
    } catch (error) { notify(error); }
  }
  $('mcp-add').addEventListener('click', () => openMcpForm());
  $('mcp-cancel').addEventListener('click', hideMcpForm);
  $('mcp-form').addEventListener('submit', saveMcpServer);
  $('mcp-transport').addEventListener('change', syncMcpTransport);
  // --- Attachments ----------------------------------------------------------
  const MAX_ATTACHMENTS = 8;
  const MAX_IMAGE_BYTES = 5 * 1024 * 1024;
  const MAX_PDF_BYTES = 8 * 1024 * 1024;
  const MAX_TEXT_BYTES = 256 * 1024;
  const IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
  const TEXT_PATTERN = /\.(txt|md|markdown|json|jsonc|ya?ml|toml|csv|log|rs|js|mjs|cjs|ts|tsx|jsx|vue|svelte|css|scss|sass|less|html?|py|go|java|c|h|cc|cpp|hpp|cs|rb|php|swift|kt|sql|xml|ini|cfg|conf|sh|bat|ps1)$/i;
  function attachmentIcon(kind) { return kind === 'document' ? '📕' : '📄'; }
  function formatSize(bytes) {
    return bytes >= 1024 * 1024 ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : `${Math.round(bytes / 1024)} KB`;
  }
  function baseName(name) {
    const value = String(name || '').split(/[\\/]/).pop().trim();
    return value || 'attachment';
  }
  function readFileAs(blob, method) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result ?? ''));
      reader.onerror = () => reject(reader.error || new Error('read failed'));
      reader[method](blob);
    });
  }
  async function attachmentFromFile(file) {
    const name = baseName(file.name);
    const type = String(file.type || '').toLowerCase();
    if (IMAGE_TYPES.includes(type)) {
      if (file.size > MAX_IMAGE_BYTES) throw new Error(t('attachmentTooLarge', { name, size: formatSize(MAX_IMAGE_BYTES) }));
      const url = await readFileAs(file, 'readAsDataURL');
      return { name, mediaType: type, kind: 'image', data: url.slice(url.indexOf(',') + 1) };
    }
    if (type === 'application/pdf' || /\.pdf$/i.test(name)) {
      if (file.size > MAX_PDF_BYTES) throw new Error(t('attachmentTooLarge', { name, size: formatSize(MAX_PDF_BYTES) }));
      const url = await readFileAs(file, 'readAsDataURL');
      return { name, mediaType: 'application/pdf', kind: 'document', data: url.slice(url.indexOf(',') + 1) };
    }
    if (!type.startsWith('text/') && !TEXT_PATTERN.test(name)) throw new Error(t('attachmentUnsupported', { name }));
    if (file.size > MAX_TEXT_BYTES) throw new Error(t('attachmentTooLarge', { name, size: formatSize(MAX_TEXT_BYTES) }));
    return { name, mediaType: 'text/plain', kind: 'text', data: await readFileAs(file, 'readAsText') };
  }
  function addAttachment(attachment) {
    if (state.attachments.length >= MAX_ATTACHMENTS) {
      notify(t('attachmentLimit', { n: MAX_ATTACHMENTS }));
      return false;
    }
    state.attachments.push(attachment);
    renderAttachments();
    return true;
  }
  function removeAttachment(index) {
    const removed = state.attachments[index];
    state.attachments.splice(index, 1);
    if (removed) {
      for (const [path, attachment] of state.mentionPaths) {
        if (attachment === removed) state.mentionPaths.delete(path);
      }
    }
    renderAttachments();
  }
  // --- @ file mentions ------------------------------------------------------
  // Typing @ in the composer lists the active project's files. Choosing one
  // inserts an @path token and attaches the file contents, so the model can
  // actually read a mentioned file (Muxi has no tool loop).
  function caretMention() {
    const input = $('prompt');
    if (!input || input.selectionStart !== input.selectionEnd) return null;
    const caret = input.selectionStart ?? input.value.length;
    const before = input.value.slice(0, caret);
    const start = before.lastIndexOf('@');
    if (start < 0) return null;
    const previous = start > 0 ? before[start - 1] : '';
    if (previous && /[\w@]/.test(previous)) return null;
    const query = before.slice(start + 1);
    if (/[\s@]/.test(query)) return null;
    let end = caret;
    while (end < input.value.length && !/\s/.test(input.value[end])) end++;
    return { start, end, query, caret };
  }
  function mentionMatches(query) {
    const needle = query.trim().toLowerCase();
    const scored = [];
    for (const path of state.files) {
      const lower = path.toLowerCase();
      const name = lower.slice(lower.lastIndexOf('/') + 1);
      let score = -1;
      if (!needle) score = 1;
      else if (name === needle) score = 5;
      else if (name.startsWith(needle)) score = 4;
      else if (lower.startsWith(needle)) score = 3;
      else if (name.includes(needle)) score = 2;
      else if (lower.includes(needle)) score = 1;
      else if (mentionSubsequence(lower, needle)) score = 0;
      if (score >= 0) scored.push({ path, score });
    }
    scored.sort((a, b) => b.score - a.score || a.path.length - b.path.length || a.path.localeCompare(b.path));
    return scored.slice(0, 50).map(item => item.path);
  }
  function mentionSubsequence(text, needle) {
    let index = 0;
    for (const character of needle) {
      index = text.indexOf(character, index);
      if (index < 0) return false;
      index++;
    }
    return true;
  }
  function renderMentionMenu() {
    const menu = $('mention-menu');
    const input = $('prompt');
    if (!menu || !input) return;
    if (!state.mention) {
      menu.hidden = true; menu.replaceChildren();
      input.setAttribute('aria-expanded', 'false'); input.removeAttribute('aria-activedescendant');
      return;
    }
    menu.hidden = false;
    input.setAttribute('aria-expanded', 'true');
    menu.replaceChildren();
    const empty = text => {
      const node = document.createElement('div'); node.className = 'mention-empty'; node.textContent = text;
      menu.append(node); input.removeAttribute('aria-activedescendant');
    };
    if (state.mentionError) { empty(state.mentionError); return; }
    if (state.mentionLoading && !state.files.length) { empty(t('loadingFiles')); return; }
    const matches = mentionMatches(state.mention.query);
    state.mention.matches = matches;
    if (!matches.length) { empty(t('mentionNoMatches')); return; }
    if (state.mention.selected >= matches.length) state.mention.selected = 0;
    matches.forEach((path, index) => {
      const item = document.createElement('button');
      item.type = 'button'; item.id = `mention-option-${index}`;
      item.className = 'mention-item' + (index === state.mention.selected ? ' selected' : '');
      item.setAttribute('role', 'option');
      item.setAttribute('aria-selected', String(index === state.mention.selected));
      item.title = path;
      const icon = document.createElement('span'); icon.className = 'mention-icon'; icon.textContent = '▤';
      const slash = path.lastIndexOf('/');
      const directory = slash < 0 ? '' : path.slice(0, slash + 1);
      const name = slash < 0 ? path : path.slice(slash + 1);
      const nameNode = document.createElement('span'); nameNode.className = 'mention-name'; nameNode.textContent = name;
      const dirNode = document.createElement('span'); dirNode.className = 'mention-dir'; dirNode.textContent = directory;
      item.append(icon, nameNode, dirNode);
      item.addEventListener('mousedown', event => { event.preventDefault(); selectMention(index); });
      menu.append(item);
    });
    const selected = menu.querySelector('.mention-item.selected');
    input.setAttribute('aria-activedescendant', selected ? selected.id : '');
    selected?.scrollIntoView({ block: 'nearest' });
  }
  function updateMentionMenu() {
    const context = caretMention();
    if (!context) { closeMentionMenu(); return; }
    const previous = state.mention;
    const keep = previous && previous.start === context.start && previous.query === context.query;
    state.mention = { ...context, selected: keep ? previous.selected : 0, matches: previous?.matches || [] };
    renderMentionMenu();
    if (!state.files.length && !state.mentionLoading && !state.mentionError) loadMentionFiles();
  }
  async function loadMentionFiles() {
    state.mentionLoading = true; state.mentionError = null; renderMentionMenu();
    try {
      const files = await invoke('list_files');
      state.files = Array.isArray(files) ? files : [];
    } catch (error) {
      state.mentionError = error instanceof Error ? error.message : String(error);
    } finally {
      state.mentionLoading = false; renderMentionMenu();
    }
  }
  function closeMentionMenu() {
    state.mention = null;
    const menu = $('mention-menu');
    const input = $('prompt');
    if (menu) { menu.hidden = true; menu.replaceChildren(); }
    if (input) { input.setAttribute('aria-expanded', 'false'); input.removeAttribute('aria-activedescendant'); }
  }
  function moveMention(step) {
    if (!state.mention || !state.mention.matches?.length) return;
    const count = state.mention.matches.length;
    state.mention.selected = (state.mention.selected + step + count) % count;
    renderMentionMenu();
  }
  function selectMention(index) {
    const mention = state.mention;
    if (!mention) return;
    const path = mention.matches?.[index];
    if (!path) return;
    const input = $('prompt');
    const before = input.value.slice(0, mention.start);
    const after = input.value.slice(mention.end);
    const suffix = after && /^\s/.test(after) ? '' : ' ';
    const insertion = `@${path}${suffix}`;
    input.value = before + insertion + after;
    const caret = before.length + insertion.length;
    input.setSelectionRange(caret, caret);
    closeMentionMenu();
    input.focus();
    attachMentionedFile(path);
  }
  async function attachMentionedFile(path) {
    if (state.mentionPaths.has(path)) return;
    const project = activeProject();
    if (!project) return;
    const root = project.path.replace(/[\\/]+$/, '');
    try {
      const attachment = await invoke('read_attachment', { path: `${root}/${path}` });
      if (!addAttachment(attachment)) return;
      state.mentionPaths.set(path, attachment);
    } catch (error) { notify(error); }
  }
  function handleMentionKey(event) {
    if (!state.mention || event.isComposing || (event.key === 'Tab' && event.shiftKey)) return false;
    const matches = state.mention.matches || [];
    if (event.key === 'ArrowDown' || (event.ctrlKey && event.key.toLowerCase() === 'j')) {
      event.preventDefault(); moveMention(1); return true;
    }
    if (event.key === 'ArrowUp' || (event.ctrlKey && event.key.toLowerCase() === 'k')) {
      event.preventDefault(); moveMention(-1); return true;
    }
    if (event.key === 'Enter' || event.key === 'Tab') {
      if (!matches.length) { closeMentionMenu(); return false; }
      event.preventDefault(); selectMention(state.mention.selected); return true;
    }
    if (event.key === 'Escape') { event.preventDefault(); closeMentionMenu(); return true; }
    return false;
  }
  // --- / skill menu ---------------------------------------------------------
  // A leading `/` in the composer lists installed skills; picking one leaves
  // `/name ` at the start, which the backend expands into a skill request.
  function caretSlash() {
    const input = $('prompt');
    if (!input) return null;
    const caret = input.selectionStart ?? 0;
    if (input.selectionEnd !== caret) return null;
    const before = input.value.slice(0, caret);
    if (!before.startsWith('/')) return null;
    const token = before.slice(1);
    if (/\s/.test(token)) return null;
    return { start: 0, end: caret, query: token };
  }
  function slashMatches(query) {
    const needle = query.trim().toLowerCase();
    return state.skills
      .filter(skill => !needle
        || skill.name.includes(needle)
        || String(skill.description || '').toLowerCase().includes(needle))
      .slice(0, 20);
  }
  function renderSlashMenu() {
    const menu = $('slash-menu');
    const input = $('prompt');
    if (!menu || !input) return;
    if (!state.slash) {
      menu.hidden = true; menu.replaceChildren();
      input.removeAttribute('aria-activedescendant');
      return;
    }
    const matches = slashMatches(state.slash.query);
    state.slash.matches = matches;
    if (!matches.length) { closeSlashMenu(); return; }
    if (state.slash.selected >= matches.length) state.slash.selected = 0;
    menu.hidden = false;
    input.setAttribute('aria-controls', 'slash-menu');
    input.setAttribute('aria-expanded', 'true');
    menu.replaceChildren();
    matches.forEach((skill, index) => {
      const item = document.createElement('button');
      item.type = 'button'; item.id = `slash-option-${index}`;
      item.className = 'mention-item' + (index === state.slash.selected ? ' selected' : '');
      item.setAttribute('role', 'option');
      item.setAttribute('aria-selected', String(index === state.slash.selected));
      item.title = skill.description || skill.name;
      const icon = document.createElement('span'); icon.className = 'mention-icon'; icon.textContent = '/';
      const name = document.createElement('span'); name.className = 'mention-name'; name.textContent = skill.name;
      const source = document.createElement('span');
      source.className = 'mention-dir';
      source.textContent = t(skill.source === 'project' ? 'skillSourceProject' : 'skillSourceGlobal');
      item.append(icon, name, source);
      item.addEventListener('mousedown', event => { event.preventDefault(); selectSlash(index); });
      menu.append(item);
    });
    const selected = menu.querySelector('.mention-item.selected');
    input.setAttribute('aria-activedescendant', selected ? selected.id : '');
    selected?.scrollIntoView({ block: 'nearest' });
  }
  function updateSlashMenu() {
    if (state.appMode === 'chat') { closeSlashMenu(); return; }
    const context = caretSlash();
    if (!context || !state.skills.length) { closeSlashMenu(); return; }
    const previous = state.slash;
    const keep = previous && previous.query === context.query;
    state.slash = { ...context, selected: keep ? previous.selected : 0, matches: previous?.matches || [] };
    renderSlashMenu();
  }
  function closeSlashMenu() {
    state.slash = null;
    const menu = $('slash-menu');
    const input = $('prompt');
    if (menu) { menu.hidden = true; menu.replaceChildren(); }
    if (input) {
      input.setAttribute('aria-controls', 'mention-menu');
      if (!state.mention) input.setAttribute('aria-expanded', 'false');
      input.removeAttribute('aria-activedescendant');
    }
  }
  function moveSlash(step) {
    if (!state.slash?.matches?.length) return;
    const count = state.slash.matches.length;
    state.slash.selected = (state.slash.selected + step + count) % count;
    renderSlashMenu();
  }
  function selectSlash(index) {
    const slash = state.slash;
    const skill = slash?.matches?.[index];
    if (!skill) return;
    const input = $('prompt');
    const after = input.value.slice(slash.end).replace(/^\s+/, '');
    const insertion = `/${skill.name} `;
    input.value = insertion + after;
    input.setSelectionRange(insertion.length, insertion.length);
    closeSlashMenu();
    input.focus();
    autoGrowPrompt();
  }
  function handleSlashKey(event) {
    if (!state.slash || event.isComposing || (event.key === 'Tab' && event.shiftKey)) return false;
    const matches = state.slash.matches || [];
    if (event.key === 'ArrowDown' || (event.ctrlKey && event.key.toLowerCase() === 'j')) {
      event.preventDefault(); moveSlash(1); return true;
    }
    if (event.key === 'ArrowUp' || (event.ctrlKey && event.key.toLowerCase() === 'k')) {
      event.preventDefault(); moveSlash(-1); return true;
    }
    if (event.key === 'Enter' || event.key === 'Tab') {
      if (!matches.length) return false;
      event.preventDefault(); selectSlash(state.slash.selected); return true;
    }
    if (event.key === 'Escape') { event.preventDefault(); closeSlashMenu(); return true; }
    return false;
  }
  function attachmentPreview(attachment) {
    if (attachment.kind === 'image') {
      const img = document.createElement('img');
      img.src = `data:${attachment.mediaType};base64,${attachment.data}`;
      img.alt = attachment.name;
      return img;
    }
    const icon = document.createElement('span');
    icon.className = 'attachment-icon';
    icon.textContent = attachmentIcon(attachment.kind);
    return icon;
  }
  // Composer attachment chips: thumbnails for images, name chips otherwise.
  function renderAttachments() {
    const host = $('attachments');
    if (!host) return;
    host.replaceChildren();
    host.hidden = state.attachments.length === 0;
    state.attachments.forEach((attachment, index) => {
      const chip = document.createElement('div');
      chip.className = `attachment-chip ${attachment.kind}`;
      const preview = document.createElement('div');
      preview.className = 'attachment-preview';
      preview.append(attachmentPreview(attachment));
      const meta = document.createElement('div');
      meta.className = 'attachment-meta';
      const name = document.createElement('span');
      name.className = 'attachment-name';
      name.textContent = attachment.name;
      name.title = attachment.name;
      const kind = document.createElement('small');
      kind.textContent = attachment.mediaType;
      meta.append(name, kind);
      const remove = document.createElement('button');
      remove.type = 'button';
      remove.className = 'attachment-remove';
      remove.textContent = '×';
      remove.title = t('removeAttachment');
      remove.setAttribute('aria-label', t('removeAttachment'));
      remove.addEventListener('click', () => removeAttachment(index));
      chip.append(preview, meta, remove);
      host.append(chip);
    });
    $('prompt').required = state.attachments.length === 0;
  }
  function messageAttachments(attachments) {
    const list = document.createElement('div');
    list.className = 'message-files';
    for (const attachment of attachments) {
      const item = document.createElement('div');
      item.className = `message-file ${attachment.kind}`;
      item.title = attachment.name;
      if (attachment.kind === 'image') {
        const img = document.createElement('img');
        img.src = `data:${attachment.mediaType};base64,${attachment.data}`;
        img.alt = attachment.name;
        img.loading = 'lazy';
        item.append(img);
      } else {
        const icon = document.createElement('span');
        icon.textContent = attachmentIcon(attachment.kind);
        const label = document.createElement('span');
        label.textContent = attachment.name;
        item.append(icon, label);
      }
      list.append(item);
    }
    return list;
  }
  const MODE_KEY = 'muxi.mode';
  const MODE_VERSION_KEY = 'muxi.modeVersion';
  const MODE_VERSION = '2';
  const MODES = ['manual', 'auto', 'plan'];
  // The default changed from Auto to Manual; drop the old default once so an
  // untouched selection does not keep the previous mode forever.
  function migrateMode() {
    try {
      if (localStorage.getItem(MODE_VERSION_KEY) === MODE_VERSION) return;
      localStorage.removeItem(MODE_KEY);
      localStorage.setItem(MODE_VERSION_KEY, MODE_VERSION);
    } catch {}
  }
  function savedMode() {
    try { const value = localStorage.getItem(MODE_KEY); if (MODES.includes(value)) return value; } catch {}
    return 'manual';
  }
  function modeHintKey(mode) {
    return mode === 'plan' ? 'modePlanHint' : mode === 'manual' ? 'modeManualHint' : 'modeAutoHint';
  }
  function applyMode() {
    const select = $('mode-select');
    select.value = state.mode;
    select.title = t('modeShortcut');
    select.setAttribute('aria-label', t('aiMode'));
    $('mode-hint').textContent = t(modeHintKey(state.mode));
  }
  function setMode(next) {
    state.mode = MODES.includes(next) ? next : 'manual';
    try { localStorage.setItem(MODE_KEY, state.mode); } catch {}
    applyMode();
  }
  function cycleMode(step) {
    const index = MODES.indexOf(state.mode);
    setMode(MODES[(index + step + MODES.length) % MODES.length]);
  }
  // --- Workspace mode ---------------------------------------------------------
  // Chat and Agent collapse the window to a conversation-first layout; only
  // Programmer shows the full IDE. Chat additionally tells the backend to run
  // the turn without tools.
  const APP_MODE_KEY = 'muxi.appMode';
  const APP_MODES = ['chat', 'agent', 'programmer'];
  function savedAppMode() {
    try { const value = localStorage.getItem(APP_MODE_KEY); if (APP_MODES.includes(value)) return value; } catch {}
    return 'programmer';
  }
  function applyAppMode() {
    document.body.classList.toggle('appmode-chat', state.appMode === 'chat');
    document.body.classList.toggle('appmode-agent', state.appMode === 'agent');
    const select = $('app-mode-select');
    if (select) {
      select.value = state.appMode;
      select.title = t('appModeTitle');
      select.setAttribute('aria-label', t('appMode'));
    }
    applyPanelState();
  }
  function setAppMode(next) {
    state.appMode = APP_MODES.includes(next) ? next : 'programmer';
    try { localStorage.setItem(APP_MODE_KEY, state.appMode); } catch {}
    applyAppMode();
  }
  // --- Model selection ------------------------------------------------------
  // The backend reads the available models from CC Switch. Only their ids and
  // display names reach the webview; choosing one makes the backend use that
  // provider's own endpoint and credentials.
  const MODEL_KEY = 'muxi.model';
  function savedModelChoice() {
    try { return localStorage.getItem(MODEL_KEY) || ''; } catch { return ''; }
  }
  function selectedModel() {
    return state.models.find(model => model.id === state.modelChoice) || null;
  }
  function currentModelText() {
    return selectedModel()?.model || state.defaultModel || state.modelText || '';
  }
  function currentProviderText() {
    return state.modelChoice ? 'anthropic' : state.providerText ?? t('noProvider');
  }
  function refreshModelLabels() {
    $('provider').textContent = state.connectError ? t('connectFailed') : currentProviderText();
    $('model').textContent = state.connectError ? t('checkConfig') : currentModelText() || t('preparingWorkspace');
  }
  function modelOptionLabel(model) {
    return model.name === model.model ? model.name : `${model.name} · ${model.model}`;
  }
  function fillModelSelect(select) {
    select.replaceChildren();
    select.hidden = state.models.length === 0;
    if (!state.models.length) return;
    const fallback = document.createElement('option');
    fallback.value = '';
    fallback.textContent = state.defaultModel && state.defaultModel !== '-'
      ? t('modelDefaultWith', { model: state.defaultModel })
      : t('modelDefault');
    select.append(fallback);
    for (const model of state.models) {
      const option = document.createElement('option');
      option.value = model.id;
      option.textContent = modelOptionLabel(model);
      option.title = modelOptionLabel(model);
      select.append(option);
    }
    select.value = state.modelChoice;
    select.setAttribute('aria-label', t('aiModel'));
  }
  function renderModelSelect() {
    if (state.modelChoice && !selectedModel()) {
      state.modelChoice = '';
      try { localStorage.removeItem(MODEL_KEY); } catch {}
    }
    fillModelSelect($('model-select'));
    syncAgentRouteSelection();
  }
  function setModelChoice(value) {
    state.modelChoice = state.models.some(model => model.id === value) ? value : '';
    try {
      if (state.modelChoice) localStorage.setItem(MODEL_KEY, state.modelChoice);
      else localStorage.removeItem(MODEL_KEY);
    } catch {}
    renderModelSelect();
    refreshModelLabels();
  }
  // --- Sidebar resizing ----------------------------------------------------
  const SIDEBAR_WIDTH_KEY = 'muxi.sidebarWidth';
  const DEFAULT_SIDEBAR_WIDTH = 228;
  const MIN_SIDEBAR_WIDTH = 170;
  const MAX_SIDEBAR_WIDTH = 480;
  let sidebarWidth = DEFAULT_SIDEBAR_WIDTH;
  const sidebarNarrow = window.matchMedia('(max-width: 550px)');
  function clampSidebarWidth(width) {
    const maxSidebar = Math.max(MIN_SIDEBAR_WIDTH, Math.min(MAX_SIDEBAR_WIDTH, window.innerWidth - 480));
    return Math.round(Math.min(Math.max(width, MIN_SIDEBAR_WIDTH), maxSidebar));
  }
  function applySidebarWidth(width) {
    const sidebar = document.querySelector('.sidebar');
    const handle = $('sidebar-resizer');
    handle.setAttribute('aria-valuemin', String(MIN_SIDEBAR_WIDTH));
    handle.setAttribute('aria-valuemax', String(clampSidebarWidth(100000)));
    if (sidebarNarrow.matches) {
      // Narrow layouts switch to the compact icon rail defined in CSS.
      sidebar.style.removeProperty('width');
      handle.setAttribute('aria-valuenow', String(sidebar.offsetWidth));
      return;
    }
    sidebarWidth = clampSidebarWidth(width);
    sidebar.style.width = `${sidebarWidth}px`;
    handle.setAttribute('aria-valuenow', String(sidebarWidth));
  }
  function savedSidebarWidth() {
    try {
      const value = Number(localStorage.getItem(SIDEBAR_WIDTH_KEY));
      if (Number.isFinite(value) && value >= MIN_SIDEBAR_WIDTH && value <= MAX_SIDEBAR_WIDTH) return value;
    } catch {}
    return DEFAULT_SIDEBAR_WIDTH;
  }
  function persistSidebarWidth() {
    try { localStorage.setItem(SIDEBAR_WIDTH_KEY, String(sidebarWidth)); } catch {}
  }
  const SIDEBAR_HIDDEN_KEY = 'muxi.sidebarHidden';
  let sidebarHidden = false;
  function savedSidebarHidden() {
    try { return localStorage.getItem(SIDEBAR_HIDDEN_KEY) === '1'; } catch { return false; }
  }
  function updateSidebarToggle() {
    const button = $('sidebar-toggle');
    if (!button) return;
    const label = t(sidebarHidden ? 'showSidebar' : 'hideSidebar');
    button.title = label;
    button.setAttribute('aria-label', label);
    button.setAttribute('aria-pressed', String(!sidebarHidden));
    button.classList.toggle('active', !sidebarHidden);
  }
  function applySidebarHidden(hidden) {
    sidebarHidden = Boolean(hidden);
    document.body.classList.toggle('sidebar-hidden', sidebarHidden);
    updateSidebarToggle();
    if (!sidebarHidden) applySidebarWidth(sidebarWidth);
  }
  function toggleSidebar() {
    if (!$('sidebar-toggle')) return;
    applySidebarHidden(!sidebarHidden);
    try { localStorage.setItem(SIDEBAR_HIDDEN_KEY, sidebarHidden ? '1' : '0'); } catch {}
  }
  $('sidebar-toggle')?.addEventListener('click', toggleSidebar);
  let sidebarResizeDrag = null;
  $('sidebar-resizer').addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    event.preventDefault();
    sidebarResizeDrag = { x: event.clientX, width: sidebarWidth };
    $('sidebar-resizer').classList.add('dragging');
    document.body.classList.add('sidebar-resizing');
    try { $('sidebar-resizer').setPointerCapture(event.pointerId); } catch {}
  });
  $('sidebar-resizer').addEventListener('pointermove', event => {
    if (!sidebarResizeDrag) return;
    applySidebarWidth(sidebarResizeDrag.width + (event.clientX - sidebarResizeDrag.x));
  });
  function endSidebarResize(event) {
    if (!sidebarResizeDrag) return;
    sidebarResizeDrag = null;
    $('sidebar-resizer').classList.remove('dragging');
    document.body.classList.remove('sidebar-resizing');
    try { $('sidebar-resizer').releasePointerCapture(event.pointerId); } catch {}
    persistSidebarWidth();
  }
  $('sidebar-resizer').addEventListener('pointerup', endSidebarResize);
  $('sidebar-resizer').addEventListener('pointercancel', endSidebarResize);
  $('sidebar-resizer').addEventListener('keydown', event => {
    if (event.key === 'ArrowLeft') { event.preventDefault(); applySidebarWidth(sidebarWidth - 24); persistSidebarWidth(); }
    else if (event.key === 'ArrowRight') { event.preventDefault(); applySidebarWidth(sidebarWidth + 24); persistSidebarWidth(); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); applySidebarWidth(DEFAULT_SIDEBAR_WIDTH); persistSidebarWidth(); }
  });
  $('sidebar-resizer').addEventListener('dblclick', () => { applySidebarWidth(DEFAULT_SIDEBAR_WIDTH); persistSidebarWidth(); });
  window.addEventListener('resize', () => applySidebarWidth(sidebarWidth));
  // --- Panel resizing ------------------------------------------------------
  const CHAT_WIDTH_KEY = 'muxi.chatWidth';
  const DEFAULT_CHAT_WIDTH = 350;
  let chatWidth = DEFAULT_CHAT_WIDTH;
  function contentInnerWidth() {
    const content = document.querySelector('.content');
    const style = getComputedStyle(content);
    return Math.max(0, content.clientWidth - (parseFloat(style.paddingLeft) || 0) - (parseFloat(style.paddingRight) || 0));
  }
  function clampChatWidth(width) {
    const minChat = 280;
    const maxChat = Math.max(minChat, Math.min(720, contentInnerWidth() - 360 - 16));
    return Math.round(Math.min(Math.max(width, minChat), maxChat));
  }
  function applyChatWidth(width) {
    const splitter = $('splitter');
    chatWidth = clampChatWidth(width);
    splitter.setAttribute('aria-valuenow', String(chatWidth));
    splitter.setAttribute('aria-valuemin', '280');
    splitter.setAttribute('aria-valuemax', String(clampChatWidth(100000)));
    applyPanelState();
  }
  const COLLAPSED_KEY = 'muxi.collapsedPanel';
  function savedCollapsed() {
    try {
      const value = localStorage.getItem(COLLAPSED_KEY);
      if (value === 'editor' || value === 'chat') return value;
      // `both` is written when the user expands the editor, so the preference
      // survives restarts; without any value the chat fills the window.
      if (value === 'both') return null;
    } catch {}
    return 'editor';
  }
  function setCollapsed(panel) {
    state.collapsed = panel === 'editor' || panel === 'chat' ? panel : null;
    try {
      if (state.collapsed) localStorage.setItem(COLLAPSED_KEY, state.collapsed);
      else localStorage.setItem(COLLAPSED_KEY, 'both');
    } catch {}
    applyPanelState();
  }
  function applyPanelState() {
    const content = document.querySelector('.content');
    if (state.appMode === 'chat' || state.appMode === 'agent') {
      // Conversation-first modes: the chat panel fills the window and the
      // editor, splitter and panel toggles stay out of the layout entirely.
      // The saved programmer-mode layout is untouched and comes back on switch.
      $('editor-panel').hidden = true;
      $('chat-panel').hidden = false;
      $('splitter').hidden = true;
      content.classList.add('panel-collapsed');
      content.style.gridTemplateColumns = 'minmax(0, 1fr)';
      $('show-chat').hidden = true;
      $('collapse-editor').hidden = true;
      $('show-editor').hidden = true;
      $('collapse-chat').hidden = true;
      return;
    }
    const collapsed = state.collapsed;
    $('editor-panel').hidden = collapsed === 'editor';
    $('chat-panel').hidden = collapsed === 'chat';
    $('splitter').hidden = collapsed !== null;
    content.classList.toggle('panel-collapsed', collapsed !== null);
    content.style.gridTemplateColumns = collapsed === null
      ? `minmax(0, 1fr) 16px ${chatWidth}px`
      : 'minmax(0, 1fr)';
    $('show-chat').hidden = collapsed !== 'chat';
    $('collapse-editor').hidden = collapsed !== null;
    $('show-editor').hidden = collapsed !== 'editor';
    $('collapse-chat').hidden = collapsed !== null;
  }
  function savedChatWidth() {
    try {
      const value = Number(localStorage.getItem(CHAT_WIDTH_KEY));
      if (Number.isFinite(value) && value >= 240 && value <= 900) return value;
    } catch {}
    return DEFAULT_CHAT_WIDTH;
  }
  function persistChatWidth() {
    try { localStorage.setItem(CHAT_WIDTH_KEY, String(chatWidth)); } catch {}
  }
  let resizeDrag = null;
  $('splitter').addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    event.preventDefault();
    resizeDrag = { x: event.clientX, width: chatWidth };
    $('splitter').classList.add('dragging');
    document.body.classList.add('panel-resizing');
    try { $('splitter').setPointerCapture(event.pointerId); } catch {}
  });
  $('splitter').addEventListener('pointermove', event => {
    if (!resizeDrag) return;
    applyChatWidth(resizeDrag.width - (event.clientX - resizeDrag.x));
  });
  function endResize(event) {
    if (!resizeDrag) return;
    resizeDrag = null;
    $('splitter').classList.remove('dragging');
    document.body.classList.remove('panel-resizing');
    try { $('splitter').releasePointerCapture(event.pointerId); } catch {}
    persistChatWidth();
  }
  $('splitter').addEventListener('pointerup', endResize);
  $('splitter').addEventListener('pointercancel', endResize);
  $('splitter').addEventListener('keydown', event => {
    if (event.key === 'ArrowLeft') { event.preventDefault(); applyChatWidth(chatWidth + 24); persistChatWidth(); }
    else if (event.key === 'ArrowRight') { event.preventDefault(); applyChatWidth(chatWidth - 24); persistChatWidth(); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); applyChatWidth(DEFAULT_CHAT_WIDTH); persistChatWidth(); }
  });
  $('splitter').addEventListener('dblclick', () => { applyChatWidth(DEFAULT_CHAT_WIDTH); persistChatWidth(); });
  $('collapse-editor').addEventListener('click', () => setCollapsed('editor'));
  $('collapse-chat').addEventListener('click', () => setCollapsed('chat'));
  $('show-editor').addEventListener('click', () => setCollapsed(null));
  $('show-chat').addEventListener('click', () => setCollapsed(null));
  window.addEventListener('resize', () => applyChatWidth(chatWidth));
  function applyLanguage() {
    document.documentElement.lang = language === 'zh' ? 'zh-CN' : 'en';
    document.querySelectorAll('[data-i18n]').forEach(node => { node.textContent = t(node.dataset.i18n); });
    document.querySelectorAll('[data-i18n-placeholder]').forEach(node => { node.placeholder = t(node.dataset.i18nPlaceholder); });
    document.querySelectorAll('[data-i18n-title]').forEach(node => { node.title = t(node.dataset.i18nTitle); });
    document.querySelectorAll('[data-i18n-aria]').forEach(node => { node.setAttribute('aria-label', t(node.dataset.i18nAria)); });
    document.querySelectorAll('.typing-label').forEach(node => { node.textContent = t('thinking'); });
    refreshMessageMetas();
    refreshLiveMetas();
    if (state.mention) renderMentionMenu();
    renderModelSelect();
    renderAgentRoutes();
    renderSkills();
    renderMcpServers();
    if (state.slash) renderSlashMenu();
    if (!$('agent-route-form').hidden) {
      $('agent-route-form-title').textContent = t(editingRouteId ? 'routeEditTitle' : 'routeAddTitle');
      $('agent-route-key').placeholder = editingRouteId ? t('routeKeyKept') : t('routeApiKeyPlaceholder');
    }
    showSettingsSection(settingsSection);
    $('setting-language').value = language;
    $('setting-voice-language').value = savedVoiceLanguage();
    $('provider').textContent = state.connectError ? t('connectFailed') : currentProviderText();
    $('model').textContent = state.connectError ? t('checkConfig') : currentModelText() || t('preparingWorkspace');
    if (state.path === null) {
      $('editor-title').textContent = t('editorTitleInitial');
      $('editor-path').textContent = t('editorPathInitial');
      $('header-file').textContent = t('getStarted');
      $('editor-lang').textContent = t('plainText');
    } else if (state.previewKind === 'image') {
      $('editor-lang').textContent = 'IMAGE';
      refreshImageMeta();
    } else if (state.previewKind === 'database') {
      $('editor-lang').textContent = 'SQLITE';
      refreshDatabasePreview();
    } else if (state.previewKind === 'spreadsheet') {
      $('editor-lang').textContent = 'EXCEL';
      refreshSpreadsheetPreview();
    } else if (state.previewKind === 'document') {
      $('editor-lang').textContent = 'WORD';
      refreshDocumentPreview();
    } else {
      $('editor-lang').textContent = displayLanguage(state.path);
    }
    refreshEditorStatus();
    renderWorkspaces();
    renderTokenTotals();
    applyMode();
    applyAppMode();
    refreshUserAvatars();
    renderAttachments();
    applyAgentName();
    if ($('settings-dialog').open) renderAvatarPicker();
    if ($('rewind-dialog').open) renderCheckpoints();
    updateComposerControlLabels();
    updateSidebarToggle();
    if (scmUi.visible) renderScm();
  }
  // --- Terminal -------------------------------------------------------------
  const TERMINAL_KEY = 'muxi.terminal';
  const TERMINAL_HEIGHT_KEY = 'muxi.terminalHeight';
  const TERMINAL_DEFAULT_HEIGHT = 280;
  const TERMINAL_KINDS = ['powershell', 'pwsh', 'cmd', 'ubuntu'];
  const TERMINAL_THEME = {
    background: '#ffffff', foreground: '#333541', cursor: '#6559be', cursorAccent: '#ffffff',
    selectionBackground: '#ddd8f5', selectionForeground: '#2b2d38',
    black: '#333541', red: '#c05252', green: '#1a8f5a', yellow: '#c4711a',
    blue: '#2563c9', magenta: '#8b5cf6', cyan: '#0f8b8d', white: '#333541',
    brightBlack: '#333541', brightRed: '#d46a6a', brightGreen: '#2aa86f',
    brightYellow: '#c86f12', brightBlue: '#4a7fdc', brightMagenta: '#a78bfa',
    brightCyan: '#2aa3a5', brightWhite: '#1f2130'
  };
  const terminalSessions = new Map();
  const terminalPending = new Map();
  const terminalExitedEarly = new Set();
  const terminalUi = { visible: false, activeId: null, height: savedTerminalHeight() };
  let terminalKind = 'powershell';

  function savedTerminalKind() {
    try {
      const value = localStorage.getItem(TERMINAL_KEY);
      if (TERMINAL_KINDS.includes(value)) return value;
    } catch {}
    return 'powershell';
  }
  function savedTerminalHeight() {
    try {
      const value = Number(localStorage.getItem(TERMINAL_HEIGHT_KEY));
      if (Number.isFinite(value) && value >= 140) return value;
    } catch {}
    return TERMINAL_DEFAULT_HEIGHT;
  }
  function applyTerminalKind(value, persist = true) {
    terminalKind = TERMINAL_KINDS.includes(value) ? value : 'powershell';
    const select = $('setting-terminal');
    if (select) select.value = terminalKind;
    if (persist) {
      try { localStorage.setItem(TERMINAL_KEY, terminalKind); } catch {}
    }
  }
  function initTerminalSetting() {
    const row = $('terminal-setting-row');
    const note = $('terminal-setting-note');
    if (row) row.hidden = !IS_WINDOWS;
    if (note) note.hidden = !IS_WINDOWS;
    if (IS_WINDOWS) applyTerminalKind(savedTerminalKind(), false);
  }
  function updateTerminalButton() {
    const button = $('terminal-button');
    if (!button) return;
    button.classList.toggle('active', terminalUi.visible);
    button.setAttribute('aria-pressed', String(terminalUi.visible));
    button.disabled = !activeProject();
    const add = $('terminal-add');
    if (add) add.disabled = !activeProject();
  }
  async function toggleTerminalPanel() {
    if (!activeProject()) return;
    if (terminalUi.visible) {
      hideTerminalPanel();
      return;
    }
    await showTerminalPanel();
  }
  async function showTerminalPanel() {
    if (!activeProject()) return;
    terminalUi.visible = true;
    $('terminal-panel').hidden = false;
    applyTerminalHeight(terminalUi.height);
    updateTerminalButton();
    const session = terminalSessions.size === 0 ? await createTerminalSession() : null;
    if (session === null && terminalSessions.size === 0) {
      hideTerminalPanel();
      return;
    }
    if (terminalSessions.size > 0) activateTerminal(terminalUi.activeId || terminalSessions.keys().next().value);
  }
  function hideTerminalPanel() {
    terminalUi.visible = false;
    $('terminal-panel').hidden = true;
    updateTerminalButton();
  }
  async function createTerminalSession() {
    if (!activeProject()) return null;
    if (typeof Terminal !== 'function' || !window.FitAddon?.FitAddon) {
      notify(t('terminalUnavailable'));
      return null;
    }
    let opened;
    try {
      opened = await invoke('terminal_open', { kind: terminalKind, cols: 80, rows: 24 });
    } catch (error) {
      console.error(error);
      notify(t('terminalOpenFailed'));
      return null;
    }
    const pane = document.createElement('div');
    pane.className = 'terminal-pane active';
    for (const existing of terminalSessions.values()) {
      existing.pane.classList.remove('active');
      existing.tab?.classList.remove('active');
      existing.tab?.setAttribute('aria-selected', 'false');
    }
    $('terminal-body').append(pane);
    const term = new Terminal({
      fontFamily: 'Consolas, "Cascadia Mono", "Courier New", monospace',
      fontSize: 12,
      lineHeight: 1.3,
      cursorBlink: true,
      scrollback: 5000,
      theme: TERMINAL_THEME,
      macOptionIsMeta: true
    });
    const fit = new window.FitAddon.FitAddon();
    term.loadAddon(fit);
    const baseTitle = opened.title || t('terminalTitle');
    const usedTitles = new Set([...terminalSessions.values()].map(item => item.title));
    let title = baseTitle;
    let suffix = 2;
    while (usedTitles.has(title)) title = `${baseTitle} ${suffix++}`;
    const session = {
      id: opened.id,
      title,
      shell: opened.shell || '',
      term, fit, pane, tab: null, exited: false
    };
    terminalSessions.set(opened.id, session);
    term.open(pane);
    const pending = terminalPending.get(opened.id);
    if (pending) {
      for (const chunk of pending) term.write(chunk);
      terminalPending.delete(opened.id);
    }
    if (terminalExitedEarly.delete(opened.id)) {
      session.exited = true;
      term.write(`\r\n\x1b[38;5;245m${t('terminalProcessExited')}\x1b[0m\r\n`);
    }
    term.onData(data => {
      if (!session.exited) invoke('terminal_write', { id: session.id, data }).catch(() => {});
    });
    term.onResize(({ cols, rows }) => {
      if (!session.exited) invoke('terminal_resize', { id: session.id, rows, cols }).catch(() => {});
    });
    terminalUi.activeId = opened.id;
    renderTerminalTabs();
    requestAnimationFrame(() => {
      if (terminalUi.visible) {
        fitTerminal(session);
        term.focus();
      }
    });
    return session;
  }
  function renderTerminalTabs() {
    const tabs = $('terminal-tabs');
    tabs.replaceChildren();
    for (const session of terminalSessions.values()) {
      const active = session.id === terminalUi.activeId;
      const tab = document.createElement('div');
      tab.className = 'terminal-tab' + (active ? ' active' : '') + (session.exited ? ' exited' : '');
      tab.setAttribute('role', 'tab');
      tab.setAttribute('aria-selected', String(active));
      tab.tabIndex = active ? 0 : -1;
      tab.title = session.title;
      const icon = document.createElement('span');
      icon.className = 'terminal-tab-icon';
      icon.textContent = '▣';
      const label = document.createElement('span');
      label.className = 'terminal-tab-label';
      label.textContent = session.title;
      const close = document.createElement('button');
      close.type = 'button';
      close.className = 'terminal-tab-close';
      close.textContent = '×';
      close.title = t('terminalClose');
      close.setAttribute('aria-label', `${t('terminalClose')}: ${session.title}`);
      close.addEventListener('click', event => {
        event.stopPropagation();
        closeTerminalSession(session.id);
      });
      tab.addEventListener('click', () => activateTerminal(session.id));
      tab.addEventListener('keydown', event => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          activateTerminal(session.id);
        }
      });
      tab.append(icon, label, close);
      session.tab = tab;
      tabs.append(tab);
    }
    $('terminal-shell').textContent = terminalSessions.get(terminalUi.activeId)?.shell || '';
    $('terminal-add').disabled = !activeProject();
  }
  function activateTerminal(id) {
    const session = terminalSessions.get(id);
    if (!session) return;
    terminalUi.activeId = id;
    for (const item of terminalSessions.values()) {
      const active = item.id === id;
      item.pane.classList.toggle('active', active);
      if (item.tab) {
        item.tab.classList.toggle('active', active);
        item.tab.setAttribute('aria-selected', String(active));
        item.tab.tabIndex = active ? 0 : -1;
      }
    }
    $('terminal-shell').textContent = session.shell || '';
    requestAnimationFrame(() => {
      if (terminalUi.visible) {
        fitTerminal(session);
        session.term.focus();
      }
    });
  }
  async function closeTerminalSession(id) {
    const session = terminalSessions.get(id);
    if (!session) return;
    const order = [...terminalSessions.keys()];
    const index = order.indexOf(id);
    terminalSessions.delete(id);
    terminalPending.delete(id);
    terminalExitedEarly.delete(id);
    session.term.dispose();
    session.pane.remove();
    try { await invoke('terminal_close', { id }); } catch {}
    if (terminalUi.activeId === id) {
      const remaining = [...terminalSessions.keys()];
      terminalUi.activeId = remaining[Math.max(0, index - 1)] || remaining[0] || null;
    }
    renderTerminalTabs();
    if (terminalUi.activeId) {
      activateTerminal(terminalUi.activeId);
    } else if (terminalUi.visible) {
      hideTerminalPanel();
    }
  }
  function handleTerminalOutput(payload) {
    const id = payload?.id;
    const data = payload?.data;
    if (!id || !Array.isArray(data)) return;
    const session = terminalSessions.get(id);
    if (session) {
      session.term.write(new Uint8Array(data));
      return;
    }
    const chunks = terminalPending.get(id) || [];
    if (chunks.length < 1024) chunks.push(new Uint8Array(data));
    terminalPending.set(id, chunks);
  }
  function handleTerminalExit(payload) {
    const session = terminalSessions.get(payload?.id);
    if (!session) {
      if (payload?.id) terminalExitedEarly.add(payload.id);
      return;
    }
    if (session.exited) return;
    session.exited = true;
    session.term.write(`\r\n\x1b[38;5;245m${t('terminalProcessExited')}\x1b[0m\r\n`);
    session.tab?.classList.add('exited');
  }
  function fitTerminal(session) {
    if (!terminalUi.visible || !session || !session.pane.classList.contains('active')) return;
    try { session.fit.fit(); } catch {}
  }
  function fitActiveTerminal() {
    fitTerminal(terminalSessions.get(terminalUi.activeId));
  }
  function terminalHeightBounds() {
    return { min: 140, max: Math.max(180, Math.round(window.innerHeight * 0.7)) };
  }
  function applyTerminalHeight(height) {
    const { min, max } = terminalHeightBounds();
    terminalUi.height = Math.min(max, Math.max(min, Math.round(height)));
    $('terminal-panel').style.height = `${terminalUi.height}px`;
    requestAnimationFrame(fitActiveTerminal);
  }
  function persistTerminalHeight() {
    try { localStorage.setItem(TERMINAL_HEIGHT_KEY, String(terminalUi.height)); } catch {}
  }
  function initTerminalResizer() {
    const resizer = $('terminal-resizer');
    let drag = null;
    resizer.addEventListener('pointerdown', event => {
      if (event.button !== 0) return;
      drag = { y: event.clientY, height: $('terminal-panel').getBoundingClientRect().height };
      resizer.classList.add('dragging');
      document.body.classList.add('terminal-resizing');
      try { resizer.setPointerCapture(event.pointerId); } catch {}
      event.preventDefault();
    });
    resizer.addEventListener('pointermove', event => {
      if (!drag) return;
      applyTerminalHeight(drag.height + drag.y - event.clientY);
    });
    const end = event => {
      if (!drag) return;
      drag = null;
      resizer.classList.remove('dragging');
      document.body.classList.remove('terminal-resizing');
      try { resizer.releasePointerCapture(event.pointerId); } catch {}
      persistTerminalHeight();
    };
    resizer.addEventListener('pointerup', end);
    resizer.addEventListener('pointercancel', end);
    resizer.addEventListener('keydown', event => {
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        applyTerminalHeight(terminalUi.height + 24);
        persistTerminalHeight();
      } else if (event.key === 'ArrowDown') {
        event.preventDefault();
        applyTerminalHeight(terminalUi.height - 24);
        persistTerminalHeight();
      } else if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        applyTerminalHeight(TERMINAL_DEFAULT_HEIGHT);
        persistTerminalHeight();
      }
    });
    resizer.addEventListener('dblclick', () => {
      applyTerminalHeight(TERMINAL_DEFAULT_HEIGHT);
      persistTerminalHeight();
    });
  }
  function initTerminalPanel() {
    applyTerminalHeight(terminalUi.height);
    initTerminalResizer();
    $('terminal-button').addEventListener('click', toggleTerminalPanel);
    $('terminal-close').addEventListener('click', hideTerminalPanel);
    $('terminal-add').addEventListener('click', () => {
      if (activeProject()) createTerminalSession();
    });
    window.addEventListener('resize', () => applyTerminalHeight(terminalUi.height));
    updateTerminalButton();
  }
  // --- Settings sidebar -----------------------------------------------------
  const SETTINGS_SECTIONS = ['general', 'appearance', 'agents', 'skills', 'mcp'];
  let settingsSection = 'general';
  function settingsSectionText(section) {
    if (section === 'appearance') return ['settingsAppearance', 'settingsAppearanceHint'];
    if (section === 'agents') return ['settingsAgents', 'settingsAgentsHint'];
    if (section === 'skills') return ['settingsSkills', 'settingsSkillsHint'];
    if (section === 'mcp') return ['settingsMcp', 'settingsMcpHint'];
    return ['settingsGeneral', 'settingsGeneralHint'];
  }
  function showSettingsSection(section) {
    settingsSection = SETTINGS_SECTIONS.includes(section) ? section : 'general';
    document.querySelectorAll('#settings-nav [data-settings-section]').forEach(button => {
      const active = button.dataset.settingsSection === settingsSection;
      button.classList.toggle('active', active);
      button.setAttribute('aria-selected', String(active));
      button.tabIndex = active ? 0 : -1;
    });
    document.querySelectorAll('#settings-dialog [data-settings-pane]').forEach(pane => {
      pane.hidden = pane.dataset.settingsPane !== settingsSection;
    });
    const [title, hint] = settingsSectionText(settingsSection);
    $('settings-section-title').textContent = t(title);
    $('settings-section-hint').textContent = t(hint);
  }
  $('settings-nav').addEventListener('click', event => {
    const button = event.target.closest('[data-settings-section]');
    if (button) showSettingsSection(button.dataset.settingsSection);
  });
  $('settings-nav').addEventListener('keydown', event => {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const index = SETTINGS_SECTIONS.indexOf(settingsSection);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? SETTINGS_SECTIONS.length - 1
      : (index + (event.key === 'ArrowDown' ? 1 : -1) + SETTINGS_SECTIONS.length) % SETTINGS_SECTIONS.length;
    showSettingsSection(SETTINGS_SECTIONS[next]);
    document.querySelector(`#settings-nav [data-settings-section="${SETTINGS_SECTIONS[next]}"]`)?.focus();
  });
  $('settings-button').addEventListener('click', () => {
    $('setting-language').value = language;
    $('setting-voice-language').value = savedVoiceLanguage();
    $('setting-boot-animation').checked = savedBootAnimation();
    renderAvatarPicker();
    renderModelSelect();
    renderAgentRoutes();
    syncAgentSettings();
    loadSkills();
    loadMcpServers();
    showSettingsSection(settingsSection);
    if (!$('settings-dialog').open) $('settings-dialog').showModal();
  });
  $('close-settings').addEventListener('click', () => $('settings-dialog').close());
  $('done-settings').addEventListener('click', () => $('settings-dialog').close());
  $('setting-language').addEventListener('change', event => setLanguage(event.target.value));
  $('setting-voice-language').addEventListener('change', event => setVoiceLanguage(event.target.value));
  $('setting-boot-animation').addEventListener('change', event => setBootAnimation(event.target.checked));
  $('setting-terminal').addEventListener('change', event => applyTerminalKind(event.target.value));
  $('setting-agent-name').addEventListener('input', event => setAgentName(event.target.value));
  $('setting-agent-instructions').addEventListener('input', event => setAgentInstructions(event.target.value));
  $('agent-route-add').addEventListener('click', () => resetRouteForm());
  $('agent-route-cancel').addEventListener('click', hideRouteForm);
  $('agent-route-form').addEventListener('submit', saveAgentRoute);
  $('mode-select').addEventListener('change', event => setMode(event.target.value));
  $('app-mode-select').addEventListener('change', event => setAppMode(event.target.value));
  $('model-select').addEventListener('change', event => setModelChoice(event.target.value));
  $('prompt').addEventListener('keydown', event => {
    if (event.key === 'Tab' && event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      cycleMode(1);
    }
  });
  const tauri = window.__TAURI__;
  const invoke = (command, args) => {
    if (!tauri?.core?.invoke) return Promise.reject(new Error(t('cannotConnectTauri')));
    return tauri.core.invoke(command, args);
  };
  let toastTimer;
  function notify(error, duration = 6000) {
    $('toast').textContent = error instanceof Error ? error.message : String(error);
    $('toast').hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { $('toast').hidden = true; }, duration);
  }
  function dirty() { return state.previewKind === null && state.path !== null && $('editor').value !== state.saved; }
  function confirmDiscard() { return !dirty() || window.confirm(t('discardChanges')); }
  function refreshEditorStatus() {
    if (state.previewKind) {
      $('save-button').disabled = true;
      $('format-button').disabled = true;
      $('file-indicator').textContent = t('readOnly');
      $('editor-status').textContent = t({
        image: 'imagePreview', database: 'databasePreview',
        spreadsheet: 'spreadsheetPreview', document: 'documentPreview'
      }[state.previewKind] || 'databasePreview');
      $('vi-mode').hidden = true;
      return;
    }
    $('save-button').disabled = state.path === null || !dirty();
    $('format-button').disabled = state.path === null;
    $('file-indicator').textContent = dirty() ? t('unsavedShort') : t('ready');
    $('editor-status').textContent = state.path ? (dirty() ? t('hasUnsaved') : t('saved')) : t('noFileOpen');
  }
  function clearEditor() {
    state.loadingFile++;
    state.path = null; state.saved = ''; state.eol = '\n'; hideComplete(); hideEditorPreview();
    if (typeof viResetEditor === 'function') viResetEditor();
    $('editor').value = ''; $('editor-wrap').hidden = true; $('highlight').textContent = ''; $('editor-empty').hidden = false;
    historyReset();
    $('editor-title').textContent = t('editorTitleInitial'); $('editor-path').textContent = t('editorPathInitial');
    $('header-file').textContent = t('getStarted'); $('editor-lang').textContent = t('plainText'); refreshEditorStatus(); updateGutter();
    markActiveTreeFile();
  }
  function activeWorkspace() {
    return state.active === null ? null : state.workspaces[state.active] || null;
  }
  function workspaceProjects(index) {
    const workspace = state.workspaces[index];
    return workspace && Array.isArray(workspace.projects) ? workspace.projects : [];
  }
  function activeProject() {
    const workspace = activeWorkspace();
    if (!workspace) return null;
    const projects = workspaceProjects(state.active);
    const selected = projects.find(project => samePath(project.path, workspace.active));
    return selected || projects[0] || null;
  }
  function renderWorkspaces() {
    const nav = $('workspaces'); nav.replaceChildren();
    state.workspaces.forEach((workspace, index) => {
      const group = document.createElement('div'); group.className = 'workspace-group';
      const row = document.createElement('div'); row.className = 'workspace-row';
      const button = document.createElement('button'); button.type = 'button';
      button.className = 'workspace' + (index === state.active ? ' active' : '');
      button.title = workspace.name; button.setAttribute('aria-label', workspace.name || t('workspace'));
      if (index === state.active) button.setAttribute('aria-current', 'true');
      const icon = document.createElement('span'); icon.textContent = '▧';
      const name = document.createElement('span'); name.textContent = workspace.name || t('workspace');
      button.append(icon, name); button.addEventListener('click', () => switchWorkspace(index));
      const add = document.createElement('button'); add.type = 'button';
      add.className = 'workspace-add'; add.textContent = '＋';
      add.title = t('addProject'); add.setAttribute('aria-label', `${t('addProject')}: ${workspace.name}`);
      add.addEventListener('click', event => { event.stopPropagation(); addProject(index); });
      const remove = document.createElement('button'); remove.type = 'button';
      remove.className = 'workspace-remove'; remove.textContent = '×';
      remove.title = t('deleteWorkspace'); remove.setAttribute('aria-label', `${t('deleteWorkspace')}: ${workspace.name}`);
      remove.addEventListener('click', event => { event.stopPropagation(); deleteWorkspace(index); });
      row.append(button, add, remove); group.append(row);
      const list = document.createElement('div'); list.className = 'workspace-projects';
      const projects = workspaceProjects(index);
      if (!projects.length) {
        const empty = document.createElement('button'); empty.type = 'button';
        empty.className = 'workspace-project-empty'; empty.textContent = t('noProjects');
        empty.addEventListener('click', () => addProject(index));
        list.append(empty);
      }
      projects.forEach(project => {
        const projectRow = document.createElement('div'); projectRow.className = 'workspace-project-row';
        const item = document.createElement('button'); item.type = 'button';
        const selected = index === state.active && samePath(project.path, workspace.active);
        item.className = 'workspace-project' + (selected ? ' active' : '');
        item.title = project.path;
        item.setAttribute('aria-label', `${workspace.name}: ${project.name || project.path}`);
        if (selected) item.setAttribute('aria-current', 'true');
        const dot = document.createElement('span'); dot.className = 'workspace-project-icon'; dot.textContent = '▧';
        const label = document.createElement('span'); label.textContent = project.name || project.path;
        item.append(dot, label);
        item.addEventListener('click', () => switchProject(index, project.path));
        const drop = document.createElement('button'); drop.type = 'button';
        drop.className = 'workspace-project-remove'; drop.textContent = '×';
        drop.title = t('removeProject'); drop.setAttribute('aria-label', `${t('removeProject')}: ${project.name || project.path}`);
        drop.addEventListener('click', () => removeProject(index, project.path));
        projectRow.append(item, drop); list.append(projectRow);
      });
      group.append(list); nav.append(group);
    });
    $('workspace-name').textContent = activeWorkspace()?.name || t('workspace');
    updateTerminalButton();
    updateScmButton();
    renderStatusBar();
  }
  function openWorkspaceDialog() {
    if (state.sending) { notify(t('waitAddWorkspace')); return; }
    const input = $('new-workspace-name');
    input.value = '';
    if (!$('workspace-dialog').open) $('workspace-dialog').showModal();
    input.focus();
  }
  $('close-workspace').addEventListener('click', () => $('workspace-dialog').close());
  $('cancel-workspace').addEventListener('click', () => $('workspace-dialog').close());
  $('workspace-dialog').addEventListener('close', () => { $('new-workspace-name').value = ''; });
  $('workspace-form').addEventListener('submit', async event => {
    event.preventDefault();
    const name = $('new-workspace-name').value.trim();
    if (!name) { $('new-workspace-name').focus(); return; }
    try {
      await invoke('create_workspace', { name });
      $('workspace-dialog').close();
      state.files = []; state.expanded.clear(); clearEditor(); resetChat();
      await refreshWorkspace();
      notify(t('workspaceCreated'), 3000);
    } catch (error) { notify(error); }
  });
  async function addProject(index) {
    if (state.sending) { notify(t('waitProject')); return; }
    try {
      if (!tauri?.dialog?.open) throw new Error(t('cannotOpenDialog'));
      const path = await tauri.dialog.open({ directory: true });
      if (!path || Array.isArray(path)) return;
      const name = path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
      const added = await invoke('add_project', { index, path, name });
      await refreshWorkspace();
      notify(added ? t('projectAdded') : t('projectExists'), 3000);
    } catch (error) { notify(error); }
  }
  async function removeProject(index, path) {
    const workspace = state.workspaces[index];
    if (!workspace) return;
    if (state.sending) { notify(t('waitProject')); return; }
    const project = workspaceProjects(index).find(item => samePath(item.path, path));
    const name = project ? (project.name || project.path) : path;
    if (!window.confirm(t('confirmRemoveProject', { name }))) return;
    if (!confirmDiscard()) return;
    try {
      await invoke('remove_project', { index, path });
      if (index === state.active) { state.files = []; state.expanded.clear(); clearEditor(); }
      await refreshWorkspace();
      notify(t('projectRemoved'), 3000);
    } catch (error) { notify(error); }
  }
  async function deleteWorkspace(index) {
    const workspace = state.workspaces[index];
    if (!workspace) return;
    if (state.sending) { notify(t('waitAddWorkspace')); return; }
    if (!window.confirm(t('confirmDeleteWorkspace', { name: workspace.name }))) return;
    if (!confirmDiscard()) return;
    try {
      await invoke('delete_workspace', { index });
      state.files = []; state.expanded.clear(); clearEditor(); resetChat();
      await refreshWorkspace();
      notify(t('workspaceDeleted'), 3000);
    } catch (error) { notify(error); }
  }
  async function switchProject(index, path) {
    const workspace = state.workspaces[index];
    if (!workspace) return;
    const current = activeProject();
    if (index === state.active && current && samePath(current.path, path)) return;
    if (state.sending) { notify(t('waitProject')); return; }
    if (!confirmDiscard()) return;
    const changedWorkspace = index !== state.active;
    try {
      await invoke('switch_project', { index, path });
      if (state.workspaces[index]) state.workspaces[index].active = path;
      state.active = index;
      state.files = []; state.expanded.clear(); clearEditor();
      if (changedWorkspace) resetChat();
      await refreshWorkspace();
      notify(t('projectChanged'), 3000);
    } catch (error) { notify(error); }
  }
  function buildTree(paths) {
    const root = { dirs: new Map(), files: [] };
    for (const path of paths) {
      if (typeof path !== 'string' || !path) continue;
      const parts = path.split('/').filter(Boolean);
      if (!parts.length) continue;
      let node = root, prefix = '';
      for (let index = 0; index < parts.length - 1; index++) {
        prefix = prefix ? `${prefix}/${parts[index]}` : parts[index];
        let dir = node.dirs.get(parts[index]);
        if (!dir) {
          dir = { name: parts[index], path: prefix, dirs: new Map(), files: [] };
          node.dirs.set(parts[index], dir);
        }
        node = dir;
      }
      node.files.push({ name: parts[parts.length - 1], path });
    }
    return root;
  }
  function renderTreeChildren(node, depth) {
    const fragment = document.createDocumentFragment();
    const dirs = Array.from(node.dirs.values()).sort((a, b) => a.name.localeCompare(b.name));
    for (const dir of dirs) {
      const open = state.expanded.has(dir.path);
      const row = document.createElement('button');
      row.type = 'button'; row.className = 'tree-row tree-toggle';
      row.dataset.path = dir.path; row.title = dir.path;
      row.style.paddingLeft = `${8 + depth * 12}px`;
      row.setAttribute('aria-expanded', String(open));
      const icon = document.createElement('span'); icon.className = 'tree-icon'; icon.textContent = open ? '▾' : '▸';
      const name = document.createElement('span'); name.className = 'tree-name'; name.textContent = dir.name;
      row.append(icon, name);
      row.addEventListener('click', () => toggleTreeDir(dir.path));
      row.addEventListener('contextmenu', event => showTreeMenu(event, dir.path));
      const children = document.createElement('div'); children.className = 'tree-children'; children.hidden = !open;
      if (open) children.append(renderTreeChildren(dir, depth + 1));
      const wrap = document.createElement('div'); wrap.className = 'tree-dir';
      wrap.append(row, children); fragment.append(wrap);
    }
    const files = node.files.slice().sort((a, b) => a.name.localeCompare(b.name));
    for (const file of files) {
      const row = document.createElement('button');
      row.type = 'button'; row.className = 'tree-row tree-file' + (file.path === state.path ? ' active' : '');
      row.dataset.path = file.path; row.title = file.path;
      row.style.paddingLeft = `${8 + depth * 12 + 15}px`;
      const icon = document.createElement('span'); icon.className = 'tree-icon'; icon.textContent = '·';
      const name = document.createElement('span'); name.className = 'tree-name'; name.textContent = file.name;
      row.append(icon, name);
      row.addEventListener('click', () => openFile(file.path));
      row.addEventListener('contextmenu', event => showTreeMenu(event, file.path));
      fragment.append(row);
    }
    return fragment;
  }
  function renderFileTree() {
    hideTreeMenu();
    const host = $('file-tree');
    host.replaceChildren();
    if (!state.tree) return;
    if (!state.tree.dirs.size && !state.tree.files.length) {
      const empty = document.createElement('div'); empty.className = 'tree-empty'; empty.textContent = t('noFilesFound');
      host.append(empty); return;
    }
    host.append(renderTreeChildren(state.tree, 0));
    const active = host.querySelector('.tree-file.active');
    if (active) active.scrollIntoView({ block: 'nearest' });
  }
  const treeMenu = $('context-menu');
  function hideTreeMenu() {
    if (!treeMenu) return;
    if (!treeMenu.hidden) treeMenu.hidden = true;
    treeMenu.replaceChildren();
  }
  function copyText(text, messageKey) {
    const done = () => notify(t(messageKey), 2500);
    const fallback = () => {
      const area = document.createElement('textarea');
      area.value = text; area.setAttribute('readonly', '');
      area.style.position = 'fixed'; area.style.top = '-1000px'; area.style.opacity = '0';
      document.body.append(area); area.select();
      try { document.execCommand('copy'); done(); }
      catch (error) { notify(error); }
      area.remove();
    };
    if (navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(text).then(done, fallback);
      return;
    }
    fallback();
  }
  function menuItem(label, options = {}) {
    const action = typeof options === 'function' ? options : options.action;
    const item = document.createElement('button');
    item.type = 'button'; item.className = 'context-item'; item.setAttribute('role', 'menuitem');
    item.textContent = label;
    if (options.active) { item.classList.add('active'); item.setAttribute('aria-checked', 'true'); }
    if (options.disabled) { item.disabled = true; item.setAttribute('aria-disabled', 'true'); }
    if (options.title) item.title = options.title;
    if (action) item.addEventListener('click', () => { hideTreeMenu(); action(); });
    return item;
  }
  function menuLabel(text) {
    const label = document.createElement('div'); label.className = 'context-label'; label.textContent = text;
    return label;
  }
  function showMenuAt(x, y, entries, placeAbove = false) {
    const items = entries.filter(Boolean);
    if (!items.length) return;
    treeMenu.replaceChildren(...items);
    treeMenu.hidden = false;
    const margin = 8;
    const rect = treeMenu.getBoundingClientRect();
    const left = Math.max(margin, Math.min(x, window.innerWidth - rect.width - margin));
    const top = placeAbove
      ? Math.max(margin, y - rect.height)
      : Math.max(margin, Math.min(y, window.innerHeight - rect.height - margin));
    treeMenu.style.left = `${left}px`; treeMenu.style.top = `${top}px`;
    Array.from(treeMenu.querySelectorAll('.context-item')).find(item => !item.disabled)?.focus();
  }
  function rootDirName() {
    const path = String(activeProject()?.path || '').replace(/[\\/]+$/, '');
    return path.split(/[\\/]/).pop() || '';
  }
  function projectRelativePath(path) {
    const root = rootDirName();
    return root ? `${root}/${path}` : path;
  }
  function showTreeMenu(event, path) {
    event.preventDefault();
    event.stopPropagation();
    showMenuAt(event.clientX, event.clientY, [
      menuItem(t('copyRelativePath'), () => copyText(projectRelativePath(path), 'relativePathCopied')),
      menuItem(t('copyAbsolutePath'), async () => {
        try { copyText(await invoke('absolute_path', { path }), 'absolutePathCopied'); }
        catch (error) { notify(error); }
      }),
      menuItem(t('revealInFolder'), async () => {
        try { await invoke('reveal_path', { path }); }
        catch (error) { notify(error); }
      }),
      menuItem(t('openWithDefault'), async () => {
        try { await invoke('open_path', { path }); }
        catch (error) { notify(error); }
      })
    ]);
  }
  treeMenu.addEventListener('keydown', event => {
    const items = Array.from(treeMenu.querySelectorAll('.context-item')).filter(item => !item.disabled);
    if (!items.length) return;
    const index = items.indexOf(document.activeElement);
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      const next = (((index < 0 ? 0 : index) + step) % items.length + items.length) % items.length;
      items[next].focus();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      hideTreeMenu();
    }
  });
  document.addEventListener('click', event => { if (!treeMenu.contains(event.target)) hideTreeMenu(); });
  document.addEventListener('contextmenu', event => {
    const element = event.target instanceof Element ? event.target : null;
    // Right-click menus are only available on file-tree rows and the user's
    // own chat messages. Everywhere else suppress the browser/webview menu.
    const allowed = Boolean(element && (element.closest('.tree-row') || element.closest('.message.user')));
    if (!allowed) event.preventDefault();
    if (!element || !element.closest('.tree-row')) hideTreeMenu();
  });
  document.addEventListener('keydown', event => { if (event.key === 'Escape') hideTreeMenu(); });
  window.addEventListener('blur', hideTreeMenu);
  window.addEventListener('resize', hideTreeMenu);
  $('file-tree').addEventListener('scroll', hideTreeMenu);
  // --- Status bar ----------------------------------------------------------
  function renderStatusBar() {
    const workspace = activeWorkspace();
    const project = activeProject();
    const projectButton = $('status-project'), branch = $('status-branch');
    projectButton.disabled = !project;
    projectButton.title = project
      ? `${t('switchProject')}\n${project.path}`
      : (workspace ? t('noProject') : t('noWorkspace'));
    $('status-project-name').textContent = project
      ? (project.name || project.path)
      : (workspace ? t('noProject') : t('noWorkspace'));
    $('status-project-path').textContent = project ? project.path : '';
    const repo = Boolean(project && state.git.repo);
    branch.disabled = !repo;
    branch.title = repo ? `${t('switchBranch')}\n${state.git.branch}` : (project ? t('noGitRepo') : t('noProject'));
    $('status-branch-name').textContent = repo ? (state.git.branch || '—') : (project ? t('noGitRepo') : '—');
    const changes = repo && state.gitChanges && state.gitChanges.repo ? state.gitChanges : null;
    const counts = $('status-changes');
    const hasLines = Boolean(changes && (changes.insertions > 0 || changes.deletions > 0));
    counts.hidden = !hasLines;
    if (hasLines) {
      $('status-add').textContent = `+${changes.insertions}`;
      $('status-del').textContent = `-${changes.deletions}`;
      counts.title = `${t('changedFiles', { count: changes.files.length })}\n${t('linesAdded', { count: changes.insertions })}\n${t('linesDeleted', { count: changes.deletions })}`;
      counts.setAttribute('aria-label', counts.title);
    }
  }
  function tokenCount(value) {
    const count = Number(value);
    return Number.isFinite(count) && count > 0 ? Math.floor(count) : 0;
  }
  function normalizeTokenTotals(value) {
    return { input: tokenCount(value && value.input), output: tokenCount(value && value.output) };
  }
  function exactTokens(value) {
    return tokenCount(value).toLocaleString(language === 'zh' ? 'zh-CN' : 'en-US');
  }
  function renderTokenTotals() {
    const { input, output } = state.tokenTotals;
    $('token-input').textContent = exactTokens(input);
    $('token-output').textContent = exactTokens(output);
    $('status-token-input').title = t('tokenInputTitle', { count: exactTokens(input) });
    $('status-token-output').title = t('tokenOutputTitle', { count: exactTokens(output) });
    $('status-tokens').setAttribute('aria-label', t('tokenUsage', { input: exactTokens(input), output: exactTokens(output) }));
  }
  async function refreshTokenTotals() {
    try {
      state.tokenTotals = normalizeTokenTotals(await invoke('token_usage'));
      renderTokenTotals();
    } catch {}
  }
  function samePath(a, b) {
    return String(a).replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase()
      === String(b).replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
  }
  function openProjectMenu(event) {
    event.preventDefault(); event.stopPropagation();
    const workspace = activeWorkspace();
    if (!workspace) return;
    const current = activeProject();
    const entries = [menuLabel(t('switchProject'))];
    const projects = workspaceProjects(state.active);
    if (!projects.length) entries.push(menuItem(t('noProjects'), { disabled: true }));
    projects.forEach(project => {
      const selected = Boolean(current && samePath(current.path, project.path));
      entries.push(menuItem(project.name || project.path, {
        active: selected,
        disabled: selected,
        title: project.path,
        action: () => switchProject(state.active, project.path)
      }));
    });
    entries.push(menuItem(t('addProject'), () => addProject(state.active)));
    const rect = event.currentTarget.getBoundingClientRect();
    showMenuAt(rect.left, rect.top - 6, entries, true);
  }
  async function switchBranch(branch) {
    if (state.sending) { notify(t('waitSwitchWorkspace')); return; }
    if (branch === state.git.branch) return;
    if (!confirmDiscard()) return;
    try {
      await invoke('switch_git_branch', { branch });
      state.files = []; state.expanded.clear(); clearEditor(); resetChat();
      await refreshWorkspace();
      notify(t('branchSwitched', { branch }), 3000);
    } catch (error) { notify(error); }
  }
  async function openBranchMenu(event) {
    event.preventDefault(); event.stopPropagation();
    if (state.active === null || !state.git.repo) return;
    const rect = event.currentTarget.getBoundingClientRect();
    let info = state.git;
    try { info = await invoke('git_info'); state.git = info; state.gitError = false; renderStatusBar(); }
    catch { return; }
    if (!info.repo) { renderStatusBar(); return; }
    const entries = [menuLabel(t('gitBranch'))];
    if (!info.branches.length) entries.push(menuItem(t('noBranches'), { disabled: true }));
    info.branches.forEach(branch => entries.push(menuItem(branch, {
      active: branch === info.branch,
      disabled: branch === info.branch,
      action: () => switchBranch(branch)
    })));
    showMenuAt(rect.left, rect.top - 6, entries, true);
  }
  $('status-project').addEventListener('click', openProjectMenu);
  $('status-branch').addEventListener('click', openBranchMenu);
  // --- Source control ------------------------------------------------------
  const SCM_GRAPH_COLORS = ['#8b7ee0', '#5fb3a1', '#d6a24a', '#d16b86', '#5f9ed6', '#a97ed6', '#6fbf73', '#c58a5a'];
  const SCM_GRAPH_HEIGHT = 34;
  const SCM_GRAPH_STEP = 12;
  const SCM_RELATIVE = {
    en: new Intl.RelativeTimeFormat('en', { numeric: 'auto' }),
    zh: new Intl.RelativeTimeFormat('zh-CN', { numeric: 'auto' })
  };
  const scmUi = {
    visible: false, loading: false, data: null, committing: false,
    expanded: false, selection: null, diff: null, diffToken: 0,
    groups: { changes: [], unversioned: [] },
    included: new Set(), known: new Set(),
    view: localStorage.getItem('muxi.scmDiffView') === 'unified' ? 'unified' : 'side',
    zoom: Number(localStorage.getItem('muxi.scmDiffZoom')) || 12,
    blocks: [], blockIndex: -1, rowElements: { old: [], new: [] }, reverting: false, diffStale: true, graphKey: '', pending: false,
    // Mirrors VS Code's graph range selector: "auto" follows the checked-out
    // branch and its upstream, "all" walks every ref.
    graphMode: localStorage.getItem('muxi.scmGraphMode') === 'all' ? 'all' : 'auto',
  };
  const SCM_DIFF_MAX_LINES = 4000;
  function scmLaneX(lane) { return 8 + lane * SCM_GRAPH_STEP; }
  function scmLaneColor(lane) { return SCM_GRAPH_COLORS[lane % SCM_GRAPH_COLORS.length]; }
  function scmWhen(seconds) {
    const delta = Math.round(Date.now() / 1000) - Number(seconds || 0);
    const formatter = SCM_RELATIVE[language] || SCM_RELATIVE.en;
    for (const [unit, size] of [['year', 31536000], ['month', 2592000], ['week', 604800], ['day', 86400], ['hour', 3600], ['minute', 60]]) {
      if (Math.abs(delta) >= size) return formatter.format(-Math.round(delta / size), unit);
    }
    return formatter.format(-Math.max(delta, 0), 'second');
  }
  function updateScmButton() {
    const button = $('scm-button');
    if (!button) return;
    button.classList.toggle('active', scmUi.visible);
    button.setAttribute('aria-pressed', String(scmUi.visible));
    button.disabled = !activeProject();
    if (button.disabled && scmUi.visible) hideScmPanel();
  }
  function toggleScmPanel() {
    if (scmUi.visible) hideScmPanel();
    else showScmPanel();
  }
  async function showScmPanel() {
    if (!activeProject()) return;
    scmUi.visible = true;
    $('scm-panel').hidden = false;
    updateScmButton();
    await loadScm();
  }
  function hideScmPanel() {
    // The popup window exists only to show the panel; it closes with the window.
    if (SCM_WINDOW) return;
    scmUi.visible = false;
    if (scmUi.expanded) {
      scmUi.expanded = false;
      applyScmExpanded();
    }
    $('scm-panel').hidden = true;
    updateScmButton();
  }
  function applyScmExpanded() {
    const panel = $('scm-panel');
    panel.classList.toggle('expanded', scmUi.expanded);
    if (scmUi.expanded) applyScmMainWidth(scmMainWidth);
    const button = $('scm-expand');
    const label = t(scmUi.expanded ? 'collapseScm' : 'expandScm');
    button.title = label;
    button.setAttribute('aria-label', label);
    button.setAttribute('aria-pressed', String(scmUi.expanded));
    $('scm-diff').hidden = !scmUi.expanded;
    applyScmDiffView();
    syncScmDiffSelection();
    if (!scmUi.expanded) return;
    if (scmUi.selection) loadScmDiff();
    else renderScmDiff();
  }
  // The commit view opens as its own window instead of covering the workspace
  // in place; re-clicking focuses the window Rust already created.
  function toggleScmExpanded() {
    if (SCM_WINDOW) return;
    invoke('open_scm_window').catch(notify);
  }
  // --- Expanded commit panel layout ---------------------------------------
  const SCM_MAIN_WIDTH_KEY = 'muxi.scmMainWidth';
  const DEFAULT_SCM_MAIN_WIDTH = 420;
  const MIN_SCM_MAIN_WIDTH = 260;
  let scmMainWidth = (() => {
    try {
      const value = Number(localStorage.getItem(SCM_MAIN_WIDTH_KEY));
      if (Number.isFinite(value) && value >= MIN_SCM_MAIN_WIDTH) return value;
    } catch {}
    return DEFAULT_SCM_MAIN_WIDTH;
  })();
  function clampScmMainWidth(width) {
    // Keep at least 280px for the diff pane so the handle cannot swallow it.
    const max = Math.max(MIN_SCM_MAIN_WIDTH, $('scm-panel').clientWidth - 280);
    return Math.round(Math.min(Math.max(width, MIN_SCM_MAIN_WIDTH), max));
  }
  function applyScmMainWidth(width) {
    scmMainWidth = clampScmMainWidth(width);
    $('scm-panel').style.setProperty('--scm-main-width', `${scmMainWidth}px`);
  }
  function persistScmMainWidth() {
    try { localStorage.setItem(SCM_MAIN_WIDTH_KEY, String(scmMainWidth)); } catch {}
  }
  function activateScmFile(file) {
    scmUi.selection = { path: file.path };
    scmUi.diff = null;
    syncScmDiffSelection();
    if (scmUi.expanded) loadScmDiff();
    else openFile(file.path);
  }
  function updateScmDiffHeader() {
    const selection = scmUi.selection;
    const label = $('scm-diff-tab');
    if (selection) {
      const name = selection.path.slice(selection.path.lastIndexOf('/') + 1);
      label.textContent = t('diffTab', { path: name });
      label.title = selection.path;
    } else {
      label.textContent = t('commit');
      label.title = '';
    }
    for (const id of ['scm-diff-open', 'scm-diff-close', 'scm-diff-prev', 'scm-diff-next']) {
      $(id).hidden = !selection;
    }
    const disabled = !selection || !scmUi.blocks.length;
    $('scm-diff-prev').disabled = disabled;
    $('scm-diff-next').disabled = disabled;
  }
  function syncScmDiffSelection() {
    const selection = scmUi.selection;
    for (const row of document.querySelectorAll('#scm-files .scm-file, #scm-unversioned-files .scm-file')) {
      row.classList.toggle('active', Boolean(selection) && row.dataset.path === selection.path);
    }
    if (scmUi.expanded) updateScmDiffHeader();
  }
  function applyScmDiffView() {
    const side = scmUi.view === 'side';
    const notice = !$('scm-diff-notice').hidden;
    $('scm-diff-panes').hidden = notice || !side;
    $('scm-diff-body').hidden = notice || side;
    const mode = $('scm-diff-mode');
    mode.textContent = t(side ? 'sideBySide' : 'unified');
    mode.title = t('switchView');
    $('scm-diff').style.setProperty('--sbs-size', `${scmUi.zoom}px`);
    $('scm-diff-old-label').textContent = 'HEAD';
    $('scm-diff-new-label').textContent = t('workingTree');
  }
  function toggleScmView() {
    scmUi.view = scmUi.view === 'side' ? 'unified' : 'side';
    localStorage.setItem('muxi.scmDiffView', scmUi.view);
    renderScmDiff();
  }
  function setScmZoom(delta) {
    scmUi.zoom = Math.min(20, Math.max(9, scmUi.zoom + delta));
    localStorage.setItem('muxi.scmDiffZoom', String(scmUi.zoom));
    $('scm-diff').style.setProperty('--sbs-size', `${scmUi.zoom}px`);
    scheduleScmGutter();
  }
  async function loadScmDiff() {
    const selection = scmUi.selection;
    if (!scmUi.expanded || !selection) return;
    const token = ++scmUi.diffToken;
    scmUi.diffStale = false;
    scmUi.diff = { path: selection.path, loading: true, text: '', binary: false, error: '', truncated: false };
    scmUi.blocks = [];
    scmUi.blockIndex = -1;
    renderScmDiff();
    try {
      const result = await invoke('git_diff_full', { path: selection.path, base: 'head' });
      if (token !== scmUi.diffToken) return;
      scmUi.diff = {
        path: selection.path,
        loading: false,
        text: String(result.text || ''),
        binary: Boolean(result.binary),
        error: '',
        truncated: Boolean(result.text && result.text.length >= 2000000),
      };
    } catch (error) {
      if (token !== scmUi.diffToken) return;
      scmUi.diff = { path: selection.path, loading: false, text: '', binary: false, error: String(error), truncated: false };
    }
    renderScmDiff();
  }
  function scmDiffLineKind(line) {
    if (line.startsWith('@@')) return 'hunk';
    if (line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff --git') || line.startsWith('index ') || line.startsWith('new file ') || line.startsWith('deleted file ') || line.startsWith('similarity index') || line.startsWith('rename ') || line.startsWith('Binary files ')) return 'meta';
    if (line.startsWith('+')) return 'add';
    if (line.startsWith('-')) return 'del';
    if (line.startsWith('\\')) return 'meta';
    return 'ctx';
  }
  /// Splits a full-context unified diff into paired rows so both sides stay
  /// aligned, and records the row index of every changed block.
  function parseScmDiffRows(text, limit = Infinity) {
    const rows = [];
    const blocks = [];
    const lines = text.split('\n');
    const truncated = lines.length > limit;
    let oldNo = 0, newNo = 0, inHunk = false;
    let deletes = [], adds = [];
    const flush = () => {
      const count = Math.max(deletes.length, adds.length);
      if (!count) return;
      const start = rows.length;
      const previous = rows[start - 1];
      const block = {
        start,
        end: start + count,
        oldStart: deletes.length ? deletes[0].no : 0,
        oldCount: deletes.length,
        newStart: adds.length ? adds[0].no - 1 : previous && previous.rightNo != null ? previous.rightNo : 0,
        newCount: adds.length,
      };
      for (let index = 0; index < count; index++) {
        const left = deletes[index] || null;
        const right = adds[index] || null;
        rows.push({
          leftNo: left ? left.no : null,
          left: left ? left.text : null,
          rightNo: right ? right.no : null,
          right: right ? right.text : null,
          kind: left && right ? 'mod' : left ? 'del' : 'add',
        });
      }
      block.end = rows.length;
      blocks.push(block);
      deletes = []; adds = [];
    };
    for (const line of lines) {
      if (rows.length >= limit) break;
      if (line.startsWith('diff --git ') || line.startsWith('index ') || line.startsWith('--- ') ||
          line.startsWith('+++ ') || line.startsWith('new file ') || line.startsWith('deleted file ') ||
          line.startsWith('old mode ') || line.startsWith('new mode ') || line.startsWith('similarity index ') ||
          line.startsWith('rename ') || line.startsWith('Binary files ')) continue;
      if (line.startsWith('@@')) {
        flush();
        const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
        if (match) { oldNo = Number(match[1]); newNo = Number(match[2]); }
        inHunk = true;
        continue;
      }
      if (!inHunk || line.startsWith('\\')) continue;
      const marker = line[0];
      const content = line.slice(1);
      if (marker === ' ') {
        flush();
        rows.push({ leftNo: oldNo++, left: content, rightNo: newNo++, right: content, kind: 'ctx' });
      } else if (marker === '-') {
        deletes.push({ no: oldNo++, text: content });
      } else if (marker === '+') {
        adds.push({ no: newNo++, text: content });
      }
    }
    flush();
    return { rows, blocks: blocks.filter(block => block.start < limit), truncated };
  }
  function scmSbsRow(number, text, kind) {
    const row = document.createElement('div');
    row.className = `sbs-row ${kind}`;
    const gutter = document.createElement('span');
    gutter.className = 'sbs-no';
    gutter.textContent = number == null ? '' : String(number);
    const code = document.createElement('span');
    code.className = 'sbs-code';
    code.textContent = text == null ? '' : text;
    row.append(gutter, code);
    return row;
  }
  function renderScmDiff() {
    const selection = scmUi.selection;
    updateScmDiffHeader();
    const oldPane = $('scm-diff-old');
    const newPane = $('scm-diff-new');
    const body = $('scm-diff-body');
    const notice = $('scm-diff-notice');
    oldPane.replaceChildren();
    newPane.replaceChildren();
    body.replaceChildren();
    scmUi.rowElements = { old: [], new: [] };
    $('scm-diff-summary').textContent = '';
    const diff = scmUi.diff;
    let message = '';
    if (!selection || !diff || diff.path !== selection.path) message = t('diffEmpty');
    else if (diff.loading) message = '…';
    else if (diff.error) message = t('diffFailed');
    else if (diff.binary) message = t('diffBinary');
    else if (!diff.text.trim()) message = t('diffNone');
    if (message) {
      notice.textContent = message;
      notice.hidden = false;
      $('scm-diff-panes').hidden = true;
      body.hidden = true;
      scmUi.blocks = [];
      $('scm-diff-gutter-track').replaceChildren();
      updateScmDiffHeader();
      return;
    }
    notice.hidden = true;
    const parsed = parseScmDiffRows(diff.text, SCM_DIFF_MAX_LINES);
    scmUi.blocks = parsed.blocks;
    const shown = parsed.rows.slice(0, SCM_DIFF_MAX_LINES);
    if (scmUi.view === 'side') {
      const oldFragment = document.createDocumentFragment();
      const newFragment = document.createDocumentFragment();
      for (const row of shown) {
        const leftKind = row.left == null ? 'blank' : row.kind === 'mod' ? 'mod' : row.kind === 'del' ? 'del' : 'ctx';
        const rightKind = row.right == null ? 'blank' : row.kind === 'mod' ? 'mod' : row.kind === 'add' ? 'add' : 'ctx';
        const leftRow = scmSbsRow(row.leftNo, row.left, leftKind);
        const rightRow = scmSbsRow(row.rightNo, row.right, rightKind);
        scmUi.rowElements.old.push(leftRow);
        scmUi.rowElements.new.push(rightRow);
        oldFragment.append(leftRow);
        newFragment.append(rightRow);
      }
      oldPane.append(oldFragment);
      newPane.append(newFragment);
    } else {
      const lines = diff.text.split('\n').slice(0, SCM_DIFF_MAX_LINES);
      const bodyFragment = document.createDocumentFragment();
      for (const line of lines) {
        const row = document.createElement('div');
        row.className = `scm-diff-line ${scmDiffLineKind(line)}`;
        row.textContent = line === '' ? ' ' : line;
        bodyFragment.append(row);
      }
      body.append(bodyFragment);
      if (parsed.truncated || diff.truncated) {
        body.append(scmEmpty(t('diffTruncated')));
      }
    }
    $('scm-diff-summary').textContent = t(scmUi.blocks.length === 1 ? 'differenceOne' : 'differences', { count: scmUi.blocks.length });
    applyScmDiffView();
    renderScmGutter();
    updateScmDiffHeader();
    oldPane.scrollTop = 0;
    newPane.scrollTop = 0;
    scheduleScmGutter();
  }
  function jumpScmDiff(delta) {
    if (!scmUi.blocks.length) return;
    scmUi.blockIndex = (scmUi.blockIndex + delta + scmUi.blocks.length) % scmUi.blocks.length;
    const block = scmUi.blocks[scmUi.blockIndex];
    const index = Math.min(block.start, scmUi.rowElements.old.length - 1);
    for (const [pane, rows] of [['scm-diff-old', scmUi.rowElements.old], ['scm-diff-new', scmUi.rowElements.new]]) {
      const element = rows[index];
      if (element) $(pane).scrollTop = Math.max(0, element.offsetTop - 56);
    }
    for (const rows of [scmUi.rowElements.old, scmUi.rowElements.new]) {
      for (const row of rows) row.classList.remove('focus');
      if (rows[index]) rows[index].classList.add('focus');
    }
  }
  /// Places one action button per change block in the divider between the two
  /// panes; hovering a button reveals the Revert action.
  function renderScmGutter() {
    const track = $('scm-diff-gutter-track');
    track.replaceChildren();
    if (!scmUi.expanded || scmUi.view !== 'side' || $('scm-diff-panes').hidden || !scmUi.blocks.length) return;
    const fragment = document.createDocumentFragment();
    scmUi.blocks.forEach((block, index) => {
      const marker = document.createElement('div');
      marker.className = 'sbs-gutter-marker';
      marker.dataset.block = String(index);
      const apply = document.createElement('button');
      apply.type = 'button';
      apply.className = 'sbs-apply';
      apply.textContent = '»';
      apply.setAttribute('aria-label', t('revertBlock'));
      apply.addEventListener('click', event => {
        event.preventDefault();
        event.stopPropagation();
        revertScmBlock(index);
      });
      const menu = document.createElement('div');
      menu.className = 'sbs-apply-menu';
      menu.setAttribute('role', 'menu');
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'sbs-apply-item';
      item.setAttribute('role', 'menuitem');
      const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      icon.setAttribute('viewBox', '0 0 16 16');
      icon.setAttribute('aria-hidden', 'true');
      const iconPath = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      iconPath.setAttribute('d', 'M6 3 3 6l3 3M3 6h6.5a3 3 0 0 1 0 6H7');
      icon.append(iconPath);
      const label = document.createElement('span');
      label.className = 'sbs-apply-label';
      label.textContent = t('revertAction');
      const shortcut = document.createElement('span');
      shortcut.className = 'sbs-shortcut';
      shortcut.textContent = 'Ctrl+Alt+R';
      item.append(icon, label, shortcut);
      item.addEventListener('click', event => {
        event.preventDefault();
        event.stopPropagation();
        revertScmBlock(index);
      });
      menu.append(item);
      marker.append(apply, menu);
      fragment.append(marker);
    });
    track.append(fragment);
    scheduleScmGutter();
  }
  let scmGutterFrame = 0;
  /// Coalesces gutter re-positioning to one layout pass per animation frame;
  /// scroll events otherwise force a synchronous layout each time.
  function scheduleScmGutter() {
    if (scmGutterFrame) return;
    scmGutterFrame = requestAnimationFrame(() => {
      scmGutterFrame = 0;
      layoutScmGutter();
    });
  }
  function layoutScmGutter() {
    const track = $('scm-diff-gutter-track');
    if (!$('scm-diff-gutter') || !track.children.length) return;
    const pane = $('scm-diff-old');
    const rows = scmUi.rowElements.old;
    if (!rows.length || !pane.clientHeight) return;
    const rowHeight = rows[0].getBoundingClientRect().height;
    if (!rowHeight) return;
    const head = pane.offsetTop;
    const top = pane.scrollTop;
    const bottom = top + pane.clientHeight;
    for (const marker of track.children) {
      const block = scmUi.blocks[Number(marker.dataset.block)];
      if (!block || block.start >= rows.length) { marker.hidden = true; continue; }
      const start = block.start;
      const end = Math.min(Math.max(block.end, start + 1), rows.length);
      const center = ((start + end) / 2) * rowHeight;
      if (center < top - rowHeight || center > bottom + rowHeight) { marker.hidden = true; continue; }
      const markerTop = head + center - top;
      marker.classList.toggle('flip', markerTop + 96 > head + pane.clientHeight);
      marker.hidden = false;
      marker.style.top = `${Math.round(markerTop)}px`;
    }
  }
  async function revertScmBlock(index) {
    const block = scmUi.blocks[index];
    const selection = scmUi.selection;
    if (!block || !selection || scmUi.reverting) return;
    scmUi.blockIndex = index;
    if (!window.confirm(t('revertBlockConfirm', { path: selection.path }))) return;
    scmUi.reverting = true;
    try {
      await invoke('git_revert_block', {
        path: selection.path,
        oldStart: block.oldStart,
        oldCount: block.oldCount,
        newStart: block.newStart,
        newCount: block.newCount,
      });
      notify(t('revertBlockDone'), 2600);
      scmUi.blockIndex = -1;
      await refreshScmState(true);
    } catch (error) {
      notify(String(error));
    } finally {
      scmUi.reverting = false;
    }
  }
  async function loadScm() {
    if (!activeProject()) {
      scmUi.data = null;
      state.git = { repo: false, branch: '', branches: [] };
      state.gitChanges = null;
      renderStatusBar();
      renderScm();
      return;
    }
    if (scmUi.loading) { scmUi.pending = true; return; }
    scmUi.loading = true;
    try {
      const data = await invoke('git_overview', { mode: scmUi.graphMode });
      scmUi.data = data;
      state.git = {
        repo: Boolean(data.repo),
        branch: data.branch || '',
        branches: (state.git && state.git.branches) || [],
      };
      state.gitChanges = data.repo ? {
        repo: true,
        files: data.files || [],
        insertions: data.insertions || 0,
        deletions: data.deletions || 0,
      } : null;
    } catch (error) {
      console.error(error);
      scmUi.data = null;
      state.git = { repo: false, branch: '', branches: [] };
      state.gitChanges = null;
    } finally {
      scmUi.loading = false;
    }
    renderStatusBar();
    renderScm();
    if (scmUi.pending) {
      scmUi.pending = false;
      loadScm();
    }
  }
  function scmGroups(files) {
    const tracked = new Map();
    const untracked = new Map();
    for (const file of files) {
      const map = file.untracked ? untracked : tracked;
      const existing = map.get(file.path);
      if (!existing) {
        map.set(file.path, {
          path: file.path,
          status: file.status,
          untracked: Boolean(file.untracked),
          staged: Boolean(file.staged),
          // Newly added files can be rolled back to the untracked list.
          added: file.status === 'A',
        });
      } else {
        existing.staged = existing.staged || Boolean(file.staged);
        existing.added = existing.added || file.status === 'A';
        if (!file.staged) existing.status = file.status;
      }
    }
    const sort = (a, b) => a.path.localeCompare(b.path);
    return {
      changes: [...tracked.values()].sort(sort),
      unversioned: [...untracked.values()].sort(sort),
    };
  }
  function reconcileScmIncluded(groups) {
    const tracked = new Set(groups.changes.map(file => file.path));
    const all = new Set([...tracked, ...groups.unversioned.map(file => file.path)]);
    for (const path of [...scmUi.included]) if (!all.has(path)) scmUi.included.delete(path);
    for (const path of tracked) if (!scmUi.known.has(path)) scmUi.included.add(path);
    for (const path of [...scmUi.known]) if (!all.has(path)) scmUi.known.delete(path);
    for (const path of all) scmUi.known.add(path);
    scmUi.groups = groups;
  }
  function scmGroupFiles(kind) {
    return kind === 'unversioned' ? scmUi.groups.unversioned : scmUi.groups.changes;
  }
  function setScmGroupIncluded(kind, checked) {
    for (const file of scmGroupFiles(kind)) {
      if (checked) scmUi.included.add(file.path);
      else scmUi.included.delete(file.path);
    }
    const host = $(kind === 'unversioned' ? 'scm-unversioned-files' : 'scm-files');
    for (const input of host.querySelectorAll('input.scm-check')) input.checked = checked;
    updateScmGroupChecks();
    syncScmCommitState();
  }
  function updateScmGroupCheck(kind) {
    const files = scmGroupFiles(kind);
    const input = $(kind === 'unversioned' ? 'scm-unversioned-check' : 'scm-changes-check');
    const count = files.filter(file => scmUi.included.has(file.path)).length;
    input.checked = files.length > 0 && count === files.length;
    input.indeterminate = count > 0 && count < files.length;
    input.disabled = files.length === 0;
  }
  function updateScmGroupChecks() {
    updateScmGroupCheck('changes');
    updateScmGroupCheck('unversioned');
  }
  function syncScmCommitState() {
    const repo = Boolean(scmUi.data && scmUi.data.repo);
    const amend = Boolean($('scm-amend') && $('scm-amend').checked);
    const message = $('scm-message').value.trim();
    const ready = repo && Boolean(message) && (amend || scmUi.included.size > 0);
    $('scm-commit').disabled = !ready || scmUi.committing;
  }
  function renderScm() {
    if (!scmUi.visible) return;
    const data = scmUi.data;
    const repo = Boolean(data && data.repo);
    const groups = scmGroups(repo ? data.files || [] : []);
    reconcileScmIncluded(groups);
    const commits = repo ? data.commits || [] : [];
    // The placeholder names the branch, so it is set here instead of via data-i18n.
    $('scm-message').placeholder = t('commitMessage', { branch: data?.branch || '' });
    $('scm-count').textContent = t(groups.changes.length === 1 ? 'fileCountOne' : 'filesCount', { count: groups.changes.length });
    $('scm-unversioned-count').textContent = t(groups.unversioned.length === 1 ? 'fileCountOne' : 'filesCount', { count: groups.unversioned.length });
    $('scm-unversioned-section').hidden = !repo || groups.unversioned.length === 0;
    syncScmFill();
    renderScmFiles($('scm-files'), groups.changes, data, 'noChanges');
    renderScmFiles($('scm-unversioned-files'), groups.unversioned, data, 'noUnversioned');
    renderScmGraphIfChanged(commits, data);
    $('scm-commit-total').hidden = commits.length === 0;
    $('scm-commit-total').textContent = String(commits.length);
    if (scmUi.selection && !groups.changes.some(file => file.path === scmUi.selection.path)
        && !groups.unversioned.some(file => file.path === scmUi.selection.path)) {
      scmUi.selection = null;
      scmUi.diff = null;
      scmUi.diffToken++;
    }
    const empty = groups.changes.length + groups.unversioned.length === 0;
    $('scm-stash').disabled = !repo || empty;
    $('scm-new-file').disabled = !repo;
    $('scm-discard-all').disabled = !repo || empty;
    updateScmGroupChecks();
    syncScmCommitState();
    syncScmDiffSelection();
    if (scmUi.expanded && scmUi.selection) {
      if (scmUi.diffStale || !scmUi.diff || scmUi.diff.path !== scmUi.selection.path) loadScmDiff();
    } else if (scmUi.expanded) renderScmDiff();
  }
  function scmEmpty(text) {
    const note = document.createElement('p');
    note.className = 'scm-empty';
    note.textContent = text;
    return note;
  }
  function scmActionButton(action, label, iconPath, handler) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'scm-file-action';
    button.dataset.action = action;
    button.title = label;
    button.setAttribute('aria-label', label);
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('focusable', 'false');
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('d', iconPath);
    svg.append(path);
    button.append(svg);
    button.addEventListener('click', event => { event.stopPropagation(); handler(); });
    return button;
  }
  async function refreshScmState(staleDiff = false) {
    if (staleDiff) scmUi.diffStale = true;
    await loadScm();
  }
  async function scmFileAction(command, args, staleDiff = false) {
    try {
      await invoke(command, args);
      await refreshScmState(staleDiff);
    } catch (error) { notify(String(error)); }
  }
  async function discardScmFile(file) {
    if (!window.confirm(t('scmDiscardConfirm', { path: file.path }))) return;
    await scmFileAction('git_discard', {
      path: file.path,
      untracked: Boolean(file.untracked),
      staged: Boolean(file.staged),
    }, true);
  }
  // Newly added files leave the commit selection when they become untracked,
  // so they do not get re-staged by the next commit.
  async function rollbackScmFile(file) {
    if (!window.confirm(t('scmRollbackConfirm', { path: file.path }))) return;
    try {
      await invoke('git_rollback', { path: file.path });
      scmUi.included.delete(file.path);
      scmUi.known.delete(file.path);
      await refreshScmState(true);
    } catch (error) { notify(String(error)); }
  }
  function renderScmFiles(host, files, data, emptyKey) {
    host.replaceChildren();
    if (!data || !data.repo) {
      if (emptyKey) host.append(scmEmpty(t(activeProject() ? 'scmNoRepo' : 'noProject')));
      return;
    }
    if (!files.length) {
      if (emptyKey) host.append(scmEmpty(t(emptyKey)));
      return;
    }
    for (const file of files) {
      const row = document.createElement('div');
      row.className = 'scm-file';
      row.setAttribute('role', 'listitem');
      row.tabIndex = 0;
      row.title = file.path;
      const check = document.createElement('input');
      check.type = 'checkbox';
      check.className = 'scm-check';
      check.checked = scmUi.included.has(file.path);
      check.title = t('includeFile');
      check.setAttribute('aria-label', t('includeFile'));
      check.addEventListener('click', event => event.stopPropagation());
      check.addEventListener('change', () => {
        if (check.checked) scmUi.included.add(file.path);
        else scmUi.included.delete(file.path);
        updateScmGroupChecks();
        syncScmCommitState();
      });
      row.append(check);
      const status = document.createElement('span');
      status.className = 'scm-file-status';
      status.dataset.status = file.status;
      status.textContent = file.status;
      status.title = file.status;
      row.append(status);
      const slash = file.path.lastIndexOf('/');
      const name = document.createElement('span');
      name.className = 'scm-file-name';
      name.textContent = slash === -1 ? file.path : file.path.slice(slash + 1);
      row.append(name);
      if (slash !== -1) {
        const dir = document.createElement('span');
        dir.className = 'scm-file-dir';
        dir.textContent = file.path.slice(0, slash);
        row.append(dir);
      }
      const actions = document.createElement('span');
      actions.className = 'scm-file-actions';
      if (file.added && !file.untracked) {
        actions.append(scmActionButton('rollback', t('scmRollback'), 'M1 4v6h6M3.51 15a9 9 0 1 0 2.13-9.36L1 10', () => rollbackScmFile(file)));
      }
      actions.append(scmActionButton('discard', t('scmDiscard'), 'M4 9h11a5 5 0 0 1 0 10h-6M4 9l4-4M4 9l4 4', () => discardScmFile(file)));
      row.append(actions);
      row.dataset.path = file.path;
      row.addEventListener('click', () => activateScmFile(file));
      row.addEventListener('dblclick', () => openFile(file.path));
      row.addEventListener('keydown', event => {
        if (event.target !== row) return;
        if (event.key === 'Enter') {
          event.preventDefault();
          activateScmFile(file);
        } else if (event.key === ' ') {
          event.preventDefault();
          check.checked = !check.checked;
          check.dispatchEvent(new Event('change'));
        }
      });
      host.append(row);
    }
  }
  function buildScmRows(commits) {
    const active = [];
    const rows = [];
    let maxLane = 0;
    for (const commit of commits) {
      const before = active.slice();
      let lane = active.indexOf(commit.hash);
      if (lane === -1) {
        lane = active.indexOf(null);
        if (lane === -1) lane = active.length;
        active[lane] = commit.hash;
      }
      maxLane = Math.max(maxLane, lane);
      const parents = commit.parents || [];
      const targets = [];
      for (let index = 0; index < parents.length; index++) {
        const parent = parents[index];
        let target = active.indexOf(parent);
        if (target === -1) {
          if (index === 0) {
            target = lane;
            active[lane] = parent;
          } else {
            target = active.indexOf(null);
            if (target === -1) target = active.length;
            active[target] = parent;
          }
        } else if (index === 0 && target !== lane) {
          active[lane] = null;
        }
        maxLane = Math.max(maxLane, target);
        targets.push(target);
      }
      if (!parents.length) active[lane] = null;
      const verticals = [];
      for (let index = 0; index < before.length; index++) {
        if (before[index]) verticals.push(index);
      }
      rows.push({ commit, lane, incoming: before[lane] === commit.hash, verticals, targets });
    }
    return { rows, maxLane };
  }
  function scmSvgLine(svg, x1, y1, x2, y2, color) {
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    const bend = Math.max(4, (y2 - y1) * 0.55);
    const curve = x1 === x2
      ? `M${x1} ${y1} L${x2} ${y2}`
      : `M${x1} ${y1} C${x1} ${y1 + bend} ${x2} ${y2 - bend} ${x2} ${y2}`;
    path.setAttribute('d', curve);
    path.setAttribute('fill', 'none');
    path.setAttribute('stroke', color);
    path.setAttribute('stroke-width', '1.8');
    path.setAttribute('stroke-linecap', 'round');
    svg.append(path);
  }
  function scmRefBadge(name) {
    const badge = document.createElement('span');
    const label = name.startsWith('HEAD -> ') ? name.slice(8) : (name.startsWith('tag: ') ? name.slice(5) : name);
    badge.className = 'scm-ref';
    if (name.startsWith('HEAD')) badge.classList.add('head');
    else if (name.startsWith('tag: ')) badge.classList.add('tag');
    else if (name.includes('/')) badge.classList.add('remote');
    else badge.classList.add('branch');
    badge.textContent = label;
    badge.title = name;
    return badge;
  }
  /// The graph is rebuilt only when the commit list actually changes;
  /// staging or saving re-runs the overview without touching HEAD.
  function renderScmGraphIfChanged(commits, data) {
    const key = `${scmUi.graphMode}\u0000${data?.upstream || ''}\u0000${commits
      .map(commit => `${commit.hash}\u0001${commit.short}\u0001${commit.subject}\u0001${(commit.refs || []).join(',')}\u0001${commit.author}\u0001${commit.time}\u0001${(commit.parents || []).join(' ')}`)
      .join('\u0002')}`;
    if (key === scmUi.graphKey) return;
    scmUi.graphKey = key;
    renderScmGraph(commits, data);
  }
  /// "Auto" labels only the branch being graphed, like VS Code; other refs
  /// that merely point at commits inside that history stay unlabelled. The
  /// "All branches" range decorates every commit.
  function scmGraphRefs(commit, data) {
    const refs = commit.refs || [];
    if (scmUi.graphMode === 'all') return refs;
    const branch = data?.branch || '';
    const upstream = data?.upstream || '';
    return refs.filter(ref => ref.startsWith('HEAD')
      || ref.startsWith('tag: ')
      || (branch && (ref === branch || ref === `origin/${branch}`))
      || (upstream && ref === upstream));
  }
  function renderScmGraph(commits, data) {
    const host = $('scm-graph');
    host.replaceChildren();
    if (!data || !data.repo) {
      host.append(scmEmpty(t(activeProject() ? 'scmNoRepo' : 'noProject')));
      return;
    }
    if (!commits.length) {
      host.append(scmEmpty(t('noCommits')));
      return;
    }
    const { rows, maxLane } = buildScmRows(commits);
    const width = 10 + Math.max(1, maxLane + 1) * SCM_GRAPH_STEP;
    for (const row of rows) {
      const commit = row.commit;
      const item = document.createElement('div');
      item.className = 'scm-commit-row';
      item.setAttribute('role', 'listitem');
      item.title = `${commit.short} ${commit.subject}`;
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      svg.setAttribute('width', String(width));
      svg.setAttribute('height', String(SCM_GRAPH_HEIGHT));
      svg.setAttribute('viewBox', `0 0 ${width} ${SCM_GRAPH_HEIGHT}`);
      svg.classList.add('scm-commit-graph');
      const middle = SCM_GRAPH_HEIGHT / 2;
      for (const lane of row.verticals) {
        const x = scmLaneX(lane);
        const end = lane === row.lane && row.incoming ? middle : SCM_GRAPH_HEIGHT;
        scmSvgLine(svg, x, 0, x, end, scmLaneColor(lane));
      }
      for (const target of row.targets) {
        scmSvgLine(svg, scmLaneX(row.lane), middle, scmLaneX(target), SCM_GRAPH_HEIGHT, scmLaneColor(target));
      }
      const dot = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
      dot.setAttribute('cx', String(scmLaneX(row.lane)));
      dot.setAttribute('cy', String(middle));
      dot.setAttribute('r', '3.4');
      dot.setAttribute('fill', scmLaneColor(row.lane));
      const hole = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
      hole.setAttribute('cx', dot.getAttribute('cx'));
      hole.setAttribute('cy', String(middle));
      hole.setAttribute('r', '1.5');
      hole.setAttribute('fill', '#20212d');
      svg.append(dot, hole);
      const main = document.createElement('div');
      main.className = 'scm-commit-main';
      const subjectRow = document.createElement('div');
      subjectRow.className = 'scm-commit-subject';
      const subject = document.createElement('span');
      subject.textContent = commit.subject || '(no message)';
      subjectRow.append(subject);
      for (const ref of scmGraphRefs(commit, data).slice(0, 3)) subjectRow.append(scmRefBadge(ref));
      const meta = document.createElement('div');
      meta.className = 'scm-commit-meta';
      const author = document.createElement('b');
      author.textContent = commit.author;
      meta.append(author, document.createTextNode(` · ${scmWhen(commit.time)}`));
      main.append(subjectRow, meta);
      item.append(svg, main);
      host.append(item);
    }
  }
  async function commitScm() {
    const message = $('scm-message').value.trim();
    if (!message) { notify(t('commitRequired')); return; }
    if (scmUi.committing) return;
    if (!scmUi.data || !scmUi.data.repo) return;
    const amend = $('scm-amend').checked;
    if (!amend && scmUi.included.size === 0) {
      notify(t('commitNothingSelected'));
      return;
    }
    scmUi.committing = true;
    syncScmCommitState();
    try {
      const files = scmUi.data.files || [];
      const included = new Set(scmUi.included);
      for (const path of included) await invoke('git_stage', { path });
      const stagedPaths = new Set(files.filter(file => file.staged).map(file => file.path));
      for (const path of stagedPaths) {
        if (!included.has(path)) await invoke('git_unstage', { path });
      }
      await invoke('git_commit', { message, amend });
      $('scm-message').value = '';
      $('scm-amend').checked = false;
      scmUi.included.clear();
      scmUi.known.clear();
      scmUi.selection = null;
      scmUi.diff = null;
      scmUi.diffToken++;
      notify(t(amend ? 'commitAmended' : 'commitDone'), 2600);
      await refreshScmState();
    } catch (error) {
      notify(`${t('commitFailed')}: ${error}`);
    } finally {
      scmUi.committing = false;
      if (scmUi.visible) syncScmCommitState();
    }
  }
  async function stashScm() {
    if (!window.confirm(t('stashConfirm'))) return;
    try {
      await invoke('git_stash');
      notify(t('stashDone'), 2600);
      scmUi.selection = null;
      scmUi.diff = null;
      await refreshScmState();
    } catch (error) { notify(String(error)); }
  }
  async function newScmFile() {
    if (!activeProject()) return;
    const answer = window.prompt(t('newFilePrompt'));
    if (answer === null) return;
    const path = answer.trim();
    if (!path) return;
    try {
      await invoke('create_file', { path });
      await refreshScmState();
      openFile(path);
    } catch (error) { notify(String(error)); }
  }
  async function discardAllScm() {
    if (!window.confirm(t('discardAllConfirm'))) return;
    scmUi.selection = null;
    scmUi.diff = null;
    try {
      await invoke('git_discard_all');
      await refreshScmState();
    } catch (error) { notify(String(error)); }
  }
  function toggleScmSection(bodyId, buttonId) {
    const body = $(bodyId), button = $(buttonId);
    const expanded = button.getAttribute('aria-expanded') !== 'false';
    button.setAttribute('aria-expanded', String(!expanded));
    body.hidden = expanded;
    syncScmFill();
  }
  /// The sections share the panel height. The last expanded section grows to
  /// fill the leftover space, so collapsing one list gives its room to the
  /// section below instead of leaving a blank gap.
  function syncScmFill() {
    const scroll = document.querySelector('.scm-scroll');
    if (!scroll) return;
    let fill = null;
    for (const section of scroll.children) {
      if (!section.classList || !(section.classList.contains('scm-section') || section.classList.contains('scm-graph'))) continue;
      section.classList.remove('scm-fill');
      if (section.hidden) continue;
      const body = section.classList.contains('scm-graph')
        ? section.querySelector('.scm-graph-list')
        : section.querySelector('#scm-changes-body, #scm-unversioned-body');
      if (body && !body.hidden) fill = section;
    }
    if (fill) fill.classList.add('scm-fill');
  }
  let scmScrollLock = false;
  function syncScmScroll(source, target) {
    if (scmScrollLock) return;
    scmScrollLock = true;
    target.scrollTop = source.scrollTop;
    scmScrollLock = false;
    scheduleScmGutter();
  }
  $('scm-button').addEventListener('click', toggleScmPanel);
  $('scm-close').addEventListener('click', hideScmPanel);
  $('scm-refresh').addEventListener('click', () => { scmUi.diffStale = true; loadScm(); });
  $('scm-expand').addEventListener('click', toggleScmExpanded);
  let scmMainResizeDrag = null;
  $('scm-main-resizer').addEventListener('pointerdown', event => {
    if (event.button !== 0 || !scmUi.expanded) return;
    event.preventDefault();
    const main = document.querySelector('.scm-main');
    scmMainResizeDrag = { x: event.clientX, width: main.getBoundingClientRect().width };
    $('scm-main-resizer').classList.add('dragging');
    document.body.classList.add('scm-main-resizing');
    try { $('scm-main-resizer').setPointerCapture(event.pointerId); } catch {}
  });
  $('scm-main-resizer').addEventListener('pointermove', event => {
    if (!scmMainResizeDrag) return;
    applyScmMainWidth(scmMainResizeDrag.width + event.clientX - scmMainResizeDrag.x);
  });
  function endScmMainResize(event) {
    if (!scmMainResizeDrag) return;
    scmMainResizeDrag = null;
    $('scm-main-resizer').classList.remove('dragging');
    document.body.classList.remove('scm-main-resizing');
    try { $('scm-main-resizer').releasePointerCapture(event.pointerId); } catch {}
    persistScmMainWidth();
  }
  $('scm-main-resizer').addEventListener('pointerup', endScmMainResize);
  $('scm-main-resizer').addEventListener('pointercancel', endScmMainResize);
  $('scm-main-resizer').addEventListener('dblclick', () => {
    applyScmMainWidth(DEFAULT_SCM_MAIN_WIDTH);
    persistScmMainWidth();
  });
  $('scm-main-resizer').addEventListener('keydown', event => {
    if (event.key === 'ArrowLeft') { event.preventDefault(); applyScmMainWidth(scmMainWidth - 24); persistScmMainWidth(); }
    else if (event.key === 'ArrowRight') { event.preventDefault(); applyScmMainWidth(scmMainWidth + 24); persistScmMainWidth(); }
    else if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); applyScmMainWidth(DEFAULT_SCM_MAIN_WIDTH); persistScmMainWidth(); }
  });
  window.addEventListener('resize', () => { if (scmUi.expanded) applyScmMainWidth(scmMainWidth); });
  $('scm-stash').addEventListener('click', stashScm);
  $('scm-new-file').addEventListener('click', newScmFile);
  $('scm-discard-all').addEventListener('click', discardAllScm);
  $('scm-changes-check').addEventListener('change', event => setScmGroupIncluded('changes', event.target.checked));
  $('scm-unversioned-check').addEventListener('change', event => setScmGroupIncluded('unversioned', event.target.checked));
  $('scm-changes-toggle').addEventListener('click', () => toggleScmSection('scm-changes-body', 'scm-changes-toggle'));
  $('scm-unversioned-toggle').addEventListener('click', () => toggleScmSection('scm-unversioned-body', 'scm-unversioned-toggle'));
  $('scm-graph-toggle').addEventListener('click', () => toggleScmSection('scm-graph', 'scm-graph-toggle'));
  $('scm-graph-mode').value = scmUi.graphMode;
  $('scm-graph-mode').addEventListener('change', event => {
    scmUi.graphMode = event.target.value === 'all' ? 'all' : 'auto';
    try { localStorage.setItem('muxi.scmGraphMode', scmUi.graphMode); } catch {}
    scmUi.graphKey = '';
    if (scmUi.visible) loadScm();
  });
  $('scm-commit-form').addEventListener('submit', event => { event.preventDefault(); commitScm(); });
  $('scm-message').addEventListener('input', syncScmCommitState);
  $('scm-amend').addEventListener('change', syncScmCommitState);
  $('scm-message').addEventListener('keydown', event => {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      commitScm();
    }
  });
  $('scm-diff-open').addEventListener('click', () => { if (scmUi.selection) openFile(scmUi.selection.path); });
  $('scm-diff-close').addEventListener('click', () => {
    scmUi.selection = null;
    scmUi.diff = null;
    scmUi.diffToken++;
    syncScmDiffSelection();
    renderScmDiff();
  });
  $('scm-diff-prev').addEventListener('click', () => jumpScmDiff(-1));
  $('scm-diff-next').addEventListener('click', () => jumpScmDiff(1));
  $('scm-diff-mode').addEventListener('click', toggleScmView);
  $('scm-diff-zoom-out').addEventListener('click', () => setScmZoom(-1));
  $('scm-diff-zoom-in').addEventListener('click', () => setScmZoom(1));
  $('scm-diff-old').addEventListener('scroll', () => syncScmScroll($('scm-diff-old'), $('scm-diff-new')));
  $('scm-diff-new').addEventListener('scroll', () => syncScmScroll($('scm-diff-new'), $('scm-diff-old')));
  window.addEventListener('resize', () => { if (scmUi.expanded) scheduleScmGutter(); });
  document.addEventListener('keydown', event => {
    if (!scmUi.visible || !scmUi.expanded || !scmUi.blocks.length) return;
    if (!event.ctrlKey || !event.altKey || event.key.toLowerCase() !== 'r') return;
    if (document.querySelector('dialog[open]')) return;
    event.preventDefault();
    revertScmBlock(scmUi.blockIndex >= 0 ? scmUi.blockIndex : 0);
  });
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !scmUi.visible) return;
    if (document.querySelector('dialog[open]')) return;
    // The standalone window stays expanded; Escape must not blank it out.
    if (SCM_WINDOW) return;
    if (scmUi.expanded) { scmUi.expanded = false; applyScmExpanded(); return; }
    hideScmPanel();
  });
  function toggleTreeDir(path) {
    if (state.expanded.has(path)) state.expanded.delete(path);
    else state.expanded.add(path);
    renderFileTree();
  }
  function revealTreePath(path) {
    const parts = path.split('/');
    let prefix = '';
    for (let index = 0; index < parts.length - 1; index++) {
      prefix = prefix ? `${prefix}/${parts[index]}` : parts[index];
      state.expanded.add(prefix);
    }
    if (state.tree) renderFileTree();
  }
  function markActiveTreeFile() {
    document.querySelectorAll('#file-tree .tree-file').forEach(node => node.classList.toggle('active', node.dataset.path === state.path));
  }
  async function loadFileTree() {
    const request = ++state.treeRequest;
    const host = $('file-tree');
    if (!host.children.length) {
      const loading = document.createElement('div'); loading.className = 'tree-empty'; loading.textContent = t('loadingFiles');
      host.replaceChildren(loading);
    }
    try {
      const files = await invoke('list_files');
      if (request !== state.treeRequest) return;
      state.files = Array.isArray(files) ? files : [];
      state.tree = buildTree(state.files);
      renderFileTree();
    } catch (error) {
      if (request !== state.treeRequest) return;
      state.tree = null;
      const message = document.createElement('div'); message.className = 'tree-empty';
      message.textContent = error instanceof Error ? error.message : String(error);
      host.replaceChildren(message);
    }
  }
  $('refresh-files').addEventListener('click', loadFileTree);
  function resetChat() {
    $('messages').replaceChildren(); state.reply = null; state.compactingNode = null;
    state.conversation = { summary: '', summary_upto: 0, messages: [] };
    state.attachments = []; state.mentionPaths.clear(); closeMentionMenu(); renderAttachments();
    setSending(false);
  }
  async function refreshWorkspace() {
    const data = await invoke('bootstrap');
    state.workspaces = data.workspaces || []; state.active = normalizeActive(data.active);
    state.providerText = data.provider || null; state.modelText = data.model || null; state.connectError = false;
    state.tokenTotals = normalizeTokenTotals(data.tokenUsage);
    $('provider').textContent = state.providerText ?? t('noProvider'); $('model').textContent = state.modelText ?? t('noModel');
    renderWorkspaces();
    renderTokenTotals();
    renderConversation(data.conversation);
    if (!activeProject()) { state.tree = null; state.expanded.clear(); renderFileTree(); }
    else loadFileTree();
    loadSkills();
    scmUi.diffStale = true;
    await loadScm();
  }
  async function switchWorkspace(index) {
    if (index === state.active || !confirmDiscard()) return;
    if (state.sending) { notify(t('waitSwitchWorkspace')); return; }
    try {
      await invoke('switch_workspace', { index });
      state.active = index; state.files = []; state.expanded.clear(); clearEditor(); resetChat(); renderWorkspaces();
      await refreshWorkspace();
    } catch (error) { notify(error); }
  }
  $('add-workspace').addEventListener('click', () => {
    if (!confirmDiscard()) return;
    openWorkspaceDialog();
  });
  function normalizeActive(active) {
    return Number.isInteger(active) && active >= 0 && active < state.workspaces.length ? active : null;
  }
  async function openSearch() {
    // File search belongs to the IDE; conversation-first modes have no editor.
    if (state.appMode !== 'programmer') return;
    if (!$('search-dialog').open) $('search-dialog').showModal();
    $('search-input').value = ''; $('search-input').focus();
    $('search-results').replaceChildren();
    const loading = document.createElement('div'); loading.className = 'empty-result'; loading.textContent = t('loadingFiles'); $('search-results').append(loading);
    try { const files = await invoke('list_files'); state.files = Array.isArray(files) ? files : []; filterFiles(); }
    catch (error) { state.files = []; filterFiles(); notify(error); }
  }
  function filterFiles() {
    const query = $('search-input').value.trim().toLowerCase();
    state.matches = state.files.filter(path => path.toLowerCase().includes(query)); state.selectedFile = 0; renderResults();
  }
  function renderResults() {
    const results = $('search-results'); results.replaceChildren();
    if (!state.matches.length) { const empty = document.createElement('div'); empty.className = 'empty-result'; empty.textContent = t('noFilesFound'); results.append(empty); return; }
    state.matches.forEach((path, index) => {
      const item = document.createElement('button'); item.type = 'button'; item.className = 'result' + (index === state.selectedFile ? ' selected' : '');
      item.textContent = path; item.setAttribute('role', 'option'); item.setAttribute('aria-selected', String(index === state.selectedFile));
      item.addEventListener('click', () => openFile(path)); results.append(item);
    });
    results.children[state.selectedFile]?.scrollIntoView({ block: 'nearest' });
  }
  const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'avif']);
  const DB_EXTENSIONS = new Set(['db', 'sqlite', 'sqlite3']);
  const SHEET_EXTENSIONS = new Set(['xlsx', 'xls', 'xlsm', 'xlsb', 'ods']);
  const DOC_EXTENSIONS = new Set(['docx', 'docm', 'doc']);
  const SHEET_MAX_COLUMNS = 100;
  function fileExtension(path) {
    const name = (path || '').split(/[\\/]/).pop();
    return name.includes('.') ? name.split('.').pop().toLowerCase() : '';
  }
  function fileKind(path) {
    const extension = fileExtension(path);
    if (IMAGE_EXTENSIONS.has(extension)) return 'image';
    if (DB_EXTENSIONS.has(extension)) return 'database';
    if (SHEET_EXTENSIONS.has(extension)) return 'spreadsheet';
    if (DOC_EXTENSIONS.has(extension)) return 'document';
    return 'text';
  }
  function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes < 0) return '';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }
  function setEditorIdentity(path, language) {
    const name = path.split(/[\\/]/).pop();
    $('editor-title').textContent = name;
    $('editor-path').textContent = path;
    $('header-file').textContent = name;
    $('editor-lang').textContent = language;
    revealTreePath(path);
  }
  function hideEditorPreview() {
    state.previewKind = null;
    state.dbPath = null;
    state.dbRequest++;
    state.sheetPath = null;
    state.sheetRequest++;
    state.docPath = null;
    state.docRequest++;
    state.imageInfo = null;
    state.dbData = null;
    state.sheetData = null;
    state.docData = null;
    $('editor-preview').hidden = true;
    $('image-preview').hidden = true;
    $('db-preview').hidden = true;
    $('sheet-preview').hidden = true;
    $('doc-preview').hidden = true;
    $('preview-image').removeAttribute('src');
    $('image-meta').textContent = '';
    $('db-meta').textContent = '';
    $('db-table-name').textContent = '';
    $('db-table-count').textContent = '';
    $('db-tables').replaceChildren();
    $('db-head').replaceChildren();
    $('db-body').replaceChildren();
    $('sheet-meta').textContent = '';
    $('sheet-name').textContent = '';
    $('sheet-count').textContent = '';
    $('sheet-tabs').replaceChildren();
    $('sheet-head').replaceChildren();
    $('sheet-body').replaceChildren();
    $('doc-meta').textContent = '';
    $('doc-body').replaceChildren();
    $('doc-note').hidden = true;
  }
  function setImageFit(fit) {
    $('image-stage').classList.toggle('actual', !fit);
    $('image-fit').setAttribute('aria-pressed', String(fit));
    $('image-actual').setAttribute('aria-pressed', String(!fit));
  }
  function refreshImageMeta() {
    const info = state.imageInfo;
    if (!info) return;
    const size = formatBytes(info.size);
    $('image-meta').textContent = info.width && info.height ? `${info.width} × ${info.height} · ${size}` : size;
  }
  function showImagePreview(path, preview) {
    state.previewKind = 'image';
    state.path = path; state.saved = ''; state.eol = '\n'; $('editor').value = '';
    state.imageInfo = { width: 0, height: 0, size: preview.size };
    $('editor-empty').hidden = true;
    $('editor-wrap').hidden = true;
    $('editor-preview').hidden = false;
    $('db-preview').hidden = true;
    $('image-preview').hidden = false;
    setEditorIdentity(path, 'IMAGE');
    const image = $('preview-image');
    image.alt = path.split(/[\\/]/).pop();
    image.src = `data:${preview.mediaType};base64,${preview.data}`;
    refreshImageMeta();
    image.onload = () => {
      if (state.path !== path || state.previewKind !== 'image') return;
      state.imageInfo = { width: image.naturalWidth, height: image.naturalHeight, size: preview.size };
      refreshImageMeta();
    };
    setImageFit(true);
    markActiveTreeFile();
    refreshEditorStatus();
  }
  function renderDbTables(tables, selected) {
    const host = $('db-tables');
    host.replaceChildren();
    if (!tables.length) {
      const empty = document.createElement('div'); empty.className = 'db-empty'; empty.textContent = t('dbEmpty'); host.append(empty); return;
    }
    tables.forEach(table => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'db-table-item' + (table.name === selected ? ' selected' : '');
      button.setAttribute('role', 'tab');
      button.setAttribute('aria-selected', String(table.name === selected));
      button.title = `${table.name} · ${table.kind === 'view' ? t('dbView') : t('dbTableKind')}`;
      const name = document.createElement('span'); name.textContent = table.name; button.append(name);
      if (table.kind === 'view') { const badge = document.createElement('small'); badge.textContent = t('dbView'); button.append(badge); }
      button.addEventListener('click', () => selectDatabaseTable(table.name));
      host.append(button);
    });
  }
  function renderDbTable(table) {
    const head = $('db-head'), body = $('db-body');
    head.replaceChildren(); body.replaceChildren();
    $('db-table-name').textContent = table ? table.name : '';
    $('db-table-count').textContent = table
      ? (table.truncated ? t('dbRows', { shown: table.rows.length, total: table.total }) : t('dbRowsAll', { total: table.total }))
      : t('dbEmpty');
    if (!table) return;
    const headRow = document.createElement('tr');
    table.columns.forEach(column => {
      const cell = document.createElement('th'); cell.scope = 'col';
      const name = document.createElement('span'); name.textContent = column.name; cell.append(name);
      if (column.kind) { const kind = document.createElement('small'); kind.textContent = column.kind; cell.append(kind); }
      headRow.append(cell);
    });
    head.append(headRow);
    if (!table.rows.length) {
      const row = document.createElement('tr');
      const cell = document.createElement('td');
      cell.colSpan = Math.max(table.columns.length, 1);
      cell.className = 'db-empty-cell';
      cell.textContent = t('dbNoRows');
      row.append(cell); body.append(row); return;
    }
    if (!table.rows.length) {
      const row = document.createElement('tr');
      const cell = document.createElement('td');
      cell.colSpan = Math.max(1, table.columns.length);
      cell.className = 'db-empty-cell';
      cell.textContent = t('dbNoRows');
      row.append(cell); body.append(row);
      return;
    }
    table.rows.forEach(values => {
      const row = document.createElement('tr');
      values.forEach(value => {
        const cell = document.createElement('td');
        if (value === null || value === undefined) {
          const span = document.createElement('span'); span.className = 'cell-null'; span.textContent = 'NULL'; cell.append(span);
        } else if (value.startsWith('<blob ')) {
          const span = document.createElement('span'); span.className = 'cell-blob'; span.textContent = value; cell.append(span);
        } else {
          cell.textContent = value;
        }
        cell.title = value ?? 'NULL';
        row.append(cell);
      });
      body.append(row);
    });
  }
  async function selectDatabaseTable(name) {
    if (state.previewKind !== 'database' || !state.dbPath) return;
    const path = state.dbPath;
    const request = ++state.dbRequest;
    try {
      const data = await invoke('read_database', { path, table: name });
      if (request !== state.dbRequest || state.previewKind !== 'database' || state.dbPath !== path) return;
      state.dbData = data;
      refreshDatabasePreview();
      refreshEditorStatus();
    } catch (error) { if (request === state.dbRequest) notify(error); }
  }
  function refreshDatabasePreview() {
    const data = state.dbData;
    if (!data) return;
    $('db-meta').textContent = t('dbTableCount', { count: data.tables.length, size: formatBytes(data.size) });
    renderDbTables(data.tables, data.table ? data.table.name : null);
    renderDbTable(data.table);
  }
  function showDatabasePreview(path, data) {
    state.previewKind = 'database';
    state.path = path; state.saved = ''; state.eol = '\n'; state.dbPath = path; $('editor').value = '';
    state.dbData = data;
    $('editor-empty').hidden = true;
    $('editor-wrap').hidden = true;
    $('editor-preview').hidden = false;
    $('image-preview').hidden = true;
    $('db-preview').hidden = false;
    $('sheet-preview').hidden = true;
    $('doc-preview').hidden = true;
    setEditorIdentity(path, 'SQLITE');
    refreshDatabasePreview();
    markActiveTreeFile();
    refreshEditorStatus();
  }
  function sheetLabel(index) {
    let label = '';
    let value = Math.max(0, index);
    while (true) {
      label = String.fromCharCode(65 + (value % 26)) + label;
      if (value < 26) break;
      value = Math.floor(value / 26) - 1;
    }
    return label;
  }
  function renderSheetTabs(sheets, selected) {
    const host = $('sheet-tabs');
    host.replaceChildren();
    if (!sheets.length) {
      const empty = document.createElement('div'); empty.className = 'db-empty'; empty.textContent = t('sheetEmpty'); host.append(empty); return;
    }
    sheets.forEach(name => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'db-table-item' + (name === selected ? ' selected' : '');
      button.setAttribute('role', 'tab');
      button.setAttribute('aria-selected', String(name === selected));
      button.title = name;
      const label = document.createElement('span'); label.textContent = name; button.append(label);
      button.addEventListener('click', () => selectSheet(name));
      host.append(button);
    });
  }
  function renderSheet(data) {
    const head = $('sheet-head'), body = $('sheet-body');
    head.replaceChildren(); body.replaceChildren();
    $('sheet-name').textContent = data ? data.name : '';
    $('sheet-count').textContent = data
      ? (data.truncated
        ? t('sheetRows', { shown: data.rows.length, total: data.totalRows, columns: data.totalColumns })
        : t('sheetRowsAll', { total: data.totalRows, columns: data.totalColumns }))
      : t('sheetEmpty');
    if (!data) return;
    const width = data.rows.length
      ? Math.min(Math.max(...data.rows.map(row => row.length), 1), SHEET_MAX_COLUMNS)
      : Math.min(data.totalColumns, SHEET_MAX_COLUMNS);
    const headRow = document.createElement('tr');
    const corner = document.createElement('th'); corner.className = 'sheet-corner'; corner.scope = 'col'; corner.textContent = '#';
    headRow.append(corner);
    for (let index = 0; index < width; index++) {
      const cell = document.createElement('th'); cell.scope = 'col';
      cell.textContent = sheetLabel(data.startColumn + index); headRow.append(cell);
    }
    head.append(headRow);
    if (!data.rows.length) {
      const row = document.createElement('tr');
      const cell = document.createElement('td');
      cell.colSpan = width + 1;
      cell.className = 'db-empty-cell';
      cell.textContent = t('sheetNoRows');
      row.append(cell); body.append(row); return;
    }
    data.rows.forEach((values, index) => {
      const row = document.createElement('tr');
      const number = document.createElement('th');
      number.className = 'sheet-row'; number.scope = 'row';
      number.textContent = data.startRow + index + 1;
      row.append(number);
      for (let column = 0; column < width; column++) {
        const value = values[column];
        const cell = document.createElement('td');
        if (value === null || value === undefined) cell.className = 'sheet-empty';
        else cell.textContent = value;
        cell.title = value ?? '';
        row.append(cell);
      }
      body.append(row);
    });
  }
  async function selectSheet(name) {
    if (state.previewKind !== 'spreadsheet' || !state.sheetPath) return;
    const path = state.sheetPath;
    const request = ++state.sheetRequest;
    try {
      const data = await invoke('read_spreadsheet', { path, sheet: name });
      if (request !== state.sheetRequest || state.previewKind !== 'spreadsheet' || state.sheetPath !== path) return;
      state.sheetData = data;
      refreshSpreadsheetPreview();
      refreshEditorStatus();
    } catch (error) { if (request === state.sheetRequest) notify(error); }
  }
  function refreshSpreadsheetPreview() {
    const data = state.sheetData;
    if (!data) return;
    $('sheet-meta').textContent = t('sheetTabCount', { count: data.sheets.length, size: formatBytes(data.size) });
    renderSheetTabs(data.sheets, data.sheet ? data.sheet.name : null);
    renderSheet(data.sheet);
  }
  function showSpreadsheetPreview(path, data) {
    state.previewKind = 'spreadsheet';
    state.path = path; state.saved = ''; state.eol = '\n'; state.sheetPath = path; $('editor').value = '';
    state.sheetData = data;
    $('editor-empty').hidden = true;
    $('editor-wrap').hidden = true;
    $('editor-preview').hidden = false;
    $('image-preview').hidden = true;
    $('db-preview').hidden = true;
    $('sheet-preview').hidden = false;
    $('doc-preview').hidden = true;
    setEditorIdentity(path, 'EXCEL');
    refreshSpreadsheetPreview();
    markActiveTreeFile();
    refreshEditorStatus();
  }
  function refreshDocumentPreview() {
    const data = state.docData;
    if (!data) return;
    $('doc-meta').textContent = t('docStats', { count: data.blocks.length, size: formatBytes(data.size) });
    const host = $('doc-body');
    host.replaceChildren();
    if (!data.blocks.length) {
      const empty = document.createElement('p'); empty.className = 'doc-empty'; empty.textContent = t('docEmpty'); host.append(empty);
    } else {
      data.blocks.forEach(block => {
        if (block.kind === 'table') {
          const table = document.createElement('table'); table.className = 'doc-table';
          const tbody = document.createElement('tbody');
          (block.rows || []).forEach(values => {
            const row = document.createElement('tr');
            (values || []).forEach(value => {
              const cell = document.createElement('td'); cell.textContent = value; row.append(cell);
            });
            tbody.append(row);
          });
          table.append(tbody); host.append(table);
        } else {
          const level = Math.min(Math.max(Number(block.level) || 0, 0), 6);
          const paragraph = document.createElement(level ? `h${level}` : 'p');
          paragraph.textContent = block.text || '';
          host.append(paragraph);
        }
      });
    }
    $('doc-note').hidden = !data.truncated;
    if (data.truncated) $('doc-note').textContent = t('docTruncated');
  }
  function showDocumentPreview(path, data) {
    state.previewKind = 'document';
    state.path = path; state.saved = ''; state.eol = '\n'; state.docPath = path; $('editor').value = '';
    state.docData = data;
    $('editor-empty').hidden = true;
    $('editor-wrap').hidden = true;
    $('editor-preview').hidden = false;
    $('image-preview').hidden = true;
    $('db-preview').hidden = true;
    $('sheet-preview').hidden = true;
    $('doc-preview').hidden = false;
    setEditorIdentity(path, 'WORD');
    refreshDocumentPreview();
    markActiveTreeFile();
    refreshEditorStatus();
  }
  async function openExternally(path) {
    if (!path) return;
    try { await invoke('open_path', { path }); }
    catch (error) { notify(error); }
  }
  async function openFile(path) {
    if (path === state.path) {
      if (state.collapsed === 'editor') setCollapsed(null);
      $('search-dialog').close();
      if (!state.previewKind) $('editor').focus();
      return;
    }
    if (!confirmDiscard()) return;
    if (state.collapsed === 'editor') setCollapsed(null);
    $('search-dialog').close();
    const request = ++state.loadingFile;
    const kind = fileKind(path);
    hideComplete();
    try {
      if (kind === 'image') {
        const preview = await invoke('read_image', { path });
        if (request !== state.loadingFile) return;
        hideEditorPreview();
        showImagePreview(path, preview);
        return;
      }
      if (kind === 'database') {
        const data = await invoke('read_database', { path });
        if (request !== state.loadingFile) return;
        hideEditorPreview();
        showDatabasePreview(path, data);
        return;
      }
      if (kind === 'spreadsheet') {
        const data = await invoke('read_spreadsheet', { path });
        if (request !== state.loadingFile) return;
        hideEditorPreview();
        showSpreadsheetPreview(path, data);
        return;
      }
      if (kind === 'document') {
        const data = await invoke('read_document', { path });
        if (request !== state.loadingFile) return;
        hideEditorPreview();
        showDocumentPreview(path, data);
        return;
      }
      const content = await invoke('read_file', { path });
      if (request !== state.loadingFile) return;
      hideEditorPreview();
      const normalized = content.replace(/\r\n/g, '\n');
      state.path = path; state.saved = normalized; state.eol = content.includes('\r\n') ? '\r\n' : '\n'; $('editor').value = normalized;
      viSetMode('normal');
      $('editor-wrap').hidden = false; $('editor-empty').hidden = true;
      setEditorIdentity(path, displayLanguage(path));
      $('editor').scrollTop = 0; $('editor').scrollLeft = 0;
      $('editor').setSelectionRange(0, 0);
      historyReset();
      $('editor').focus({ preventScroll: true });
      $('editor').scrollTop = 0; $('editor').scrollLeft = 0;
      renderHighlight(); refreshEditorStatus(); updateGutter();
      setTimeout(() => {
        if (state.path !== path) return;
        $('editor').scrollTop = 0; $('editor').scrollLeft = 0;
        syncHighlightScroll();
        updateBlockCaret(); updateGutter();
      }, 60);
    } catch (error) { if (request === state.loadingFile) notify(error); }
  }
  async function saveFile() {
    if (state.previewKind) return true;
    if (!state.path || !dirty()) return true;
    const path = state.path, text = $('editor').value;
    const content = state.eol === '\r\n' ? text.replace(/\n/g, '\r\n') : text;
    try {
      await invoke('save_file', { path, content });
      if (state.path === path) { state.saved = text; refreshEditorStatus(); }
      if (scmUi.selection && scmUi.selection.path === path) scmUi.diffStale = true;
      loadScm();
      return true;
    } catch (error) { notify(error); return false; }
  }
  function formatBuffer() {
    if (state.path === null || state.previewKind) return;
    const editor = $('editor');
    const original = editor.value;
    const formatted = formatText(original, state.path);
    if (formatted === null) { notify(t('formatUnsupported')); return; }
    if (formatted === original) { notify(t('formatNoChange'), 2200); return; }
    const caret = viCaretPos();
    const before = original.slice(0, caret);
    const oldLines = original.split('\n');
    const oldLine = Math.min(before.split('\n').length - 1, oldLines.length - 1);
    const oldColumn = caret - (before.lastIndexOf('\n') + 1);
    const contentColumn = Math.max(0, oldColumn - (/^[ \t]*/.exec(oldLines[oldLine])[0].length));
    hideComplete();
    vi.executing = true;
    editor.focus();
    editor.setSelectionRange(0, original.length);
    const applied = document.execCommand('insertText', false, formatted);
    vi.executing = false;
    hideComplete();
    if (!applied) { notify(t('formatFailed')); return; }
    const lines = formatted.split('\n');
    const line = Math.min(oldLine, lines.length - 1);
    let pos = 0;
    for (let i = 0; i < line; i++) pos += lines[i].length + 1;
    pos += Math.min(/^[ \t]*/.exec(lines[line])[0].length + contentColumn, lines[line].length);
    if (vi.mode === 'insert') { editor.setSelectionRange(pos, pos); scrollCaretIntoView(); updateBlockCaret(); }
    else setCaret(pos);
    historyTouchSelection();
    renderHighlight(); updateGutter(); refreshEditorStatus();
    notify(t('formatDone'), 2200);
  }
  $('search-button').addEventListener('click', openSearch); $('empty-search').addEventListener('click', openSearch);
  $('search-input').addEventListener('input', filterFiles);
  $('search-input').addEventListener('keydown', event => {
    const down = event.key === 'ArrowDown' || (event.ctrlKey && event.key.toLowerCase() === 'j');
    const up = event.key === 'ArrowUp' || (event.ctrlKey && event.key.toLowerCase() === 'k');
    if ((down || up) && state.matches.length) { event.preventDefault(); state.selectedFile = (state.selectedFile + (down ? 1 : -1) + state.matches.length) % state.matches.length; renderResults(); }
    else if (event.key === 'Enter' && state.matches.length) { event.preventDefault(); openFile(state.matches[state.selectedFile]); }
  });
  $('editor').addEventListener('input', event => {
    historyRecord(event.inputType);
    refreshEditorStatus(); renderHighlight(); updateGutter();
    if (!event.isComposing && vi.mode === 'insert') showComplete(); else hideComplete();
    if (vi.mode !== 'insert') updateBlockCaret();
  });
  $('editor').addEventListener('scroll', () => { syncHighlightScroll(); positionComplete(); updateBlockCaret(); updateGutter(); });
  $('editor').addEventListener('mousedown', hideComplete);
  $('editor').addEventListener('blur', () => { hideComplete(); updateBlockCaret(); });
  $('editor').addEventListener('focus', updateBlockCaret);
  $('editor').addEventListener('paste', event => { if (vi.mode !== 'insert') event.preventDefault(); });
  $('editor').addEventListener('cut', event => { if (vi.mode !== 'insert') event.preventDefault(); });
  $('editor').addEventListener('beforeinput', event => {
    if (vi.executing) return;
    if (vi.mode === 'insert') return;
    if (event.inputType === 'historyUndo' || event.inputType === 'historyRedo') return;
    event.preventDefault();
  });
  $('editor').addEventListener('keydown', event => {
    if (!complete.active) return;
    if (vi.mode !== 'insert') { hideComplete(); return; }
    const key = event.key;
    if (key === 'ArrowDown' || (event.ctrlKey && key.toLowerCase() === 'j')) { event.preventDefault(); event.stopImmediatePropagation(); moveComplete(1); }
    else if (key === 'ArrowUp' || (event.ctrlKey && key.toLowerCase() === 'k')) { event.preventDefault(); event.stopImmediatePropagation(); moveComplete(-1); }
    else if (key === 'Tab' || (key === 'Enter' && !event.shiftKey)) { event.preventDefault(); event.stopImmediatePropagation(); acceptComplete(); }
    // Escape must bubble to the Vim handler so INSERT also exits.
    else if (key === 'Escape') { hideComplete(); }
  });
  $('save-button').addEventListener('click', saveFile);
  $('image-fit').addEventListener('click', () => setImageFit(true));
  $('image-actual').addEventListener('click', () => setImageFit(false));
  $('sheet-open').addEventListener('click', () => openExternally(state.sheetPath));
  $('doc-open').addEventListener('click', () => openExternally(state.docPath));
  $('format-button').addEventListener('click', formatBuffer);
  document.addEventListener('keydown', event => {
    if (event.target?.closest?.('#terminal-panel')) return;
    if (event.ctrlKey && event.key.toLowerCase() === 'p') { event.preventDefault(); if (!$('rewind-dialog').open) openSearch(); }
    if (event.ctrlKey && event.key.toLowerCase() === 's') { event.preventDefault(); saveFile(); }
    if (event.ctrlKey && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 'b') {
      if (SCM_WINDOW || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      toggleSidebar();
    }
  });
  window.addEventListener('beforeunload', event => { if (dirty()) { event.preventDefault(); event.returnValue = ''; } });
  // --- Markdown rendering ---------------------------------------------------
  // Assistant replies arrive as Markdown. Rendering is DOM-only: every piece of
  // model text becomes a Text node, so raw HTML in a reply is displayed as text
  // and can never execute. Unsupported syntax is shown verbatim.
  const MD_MAX = 200000;
  const MD_RENDER_MS = 32;
  const MD_ESCAPABLE = '\\`*_{}[]()#+-.!>|~';
  const MD_LANG_ALIASES = {
    js: 'js', javascript: 'js', mjs: 'js', cjs: 'js', jsx: 'jsx', ts: 'ts', typescript: 'ts', tsx: 'tsx',
    rs: 'rust', rust: 'rust', py: 'python', python: 'python',
    sh: 'shell', bash: 'shell', zsh: 'shell', fish: 'shell', shell: 'shell',
    golang: 'go', go: 'go', json: 'json', jsonc: 'json', json5: 'json', toml: 'toml',
    yaml: 'yaml', yml: 'yaml', css: 'css', scss: 'scss', sass: 'scss', less: 'scss', sql: 'sql',
    html: 'html', htm: 'html', xml: 'xml', svg: 'xml', md: 'markdown', markdown: 'markdown',
    vue: 'vue', svelte: 'svelte',
    c: 'java', h: 'java', cpp: 'java', 'c++': 'java', cc: 'java', hpp: 'java', cs: 'java', csharp: 'java',
    java: 'java', kt: 'java', kotlin: 'java',
    text: '', txt: '', plaintext: '', plain: '',
  };

  function mdFenceOpen(line) {
    const match = /^ {0,3}(`{3,}|~{3,})[ \t]*([^ \t`]*)[ \t]*$/.exec(line);
    return match ? { marker: match[1][0], length: match[1].length, lang: match[2] } : null;
  }
  function mdFenceClose(line, marker, length) {
    const match = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line);
    return !!match && match[1][0] === marker && match[1].length >= length;
  }
  function mdHr(line) { return /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/.test(line); }
  function mdListMarker(line) {
    const match = /^( *)([-*+]|\d{1,9}[.)])([ \t]+)(.*)$/.exec(line);
    if (!match) return null;
    return { indent: match[1].length, marker: match[2], ordered: /\d/.test(match[2]), text: match[4] };
  }
  function mdSplitRow(line) {
    let text = line.trim();
    if (text.startsWith('|')) text = text.slice(1);
    if (text.endsWith('|') && !text.endsWith('\\|')) text = text.slice(0, -1);
    const cells = [];
    let cell = '';
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (c === '\\' && text[i + 1] === '|') { cell += '|'; i++; continue; }
      if (c === '|') { cells.push(cell.trim()); cell = ''; continue; }
      cell += c;
    }
    cells.push(cell.trim());
    return cells;
  }
  function mdTableAligns(line) {
    const cells = mdSplitRow(line);
    if (!cells.length || !cells.every(cell => /^:?-+:?$/.test(cell))) return null;
    return cells.map(cell => (cell.startsWith(':') && cell.endsWith(':') ? 'center'
      : cell.endsWith(':') ? 'right' : cell.startsWith(':') ? 'left' : ''));
  }
  function mdFindBracket(text, start) {
    let depth = 0;
    for (let i = start; i < text.length; i++) {
      const c = text[i];
      if (c === '\\') { i++; continue; }
      if (c === '[') depth++;
      else if (c === ']') { if (depth === 0) return i; depth--; }
    }
    return -1;
  }
  function mdEmphasisClose(text, start, marker) {
    for (let i = start + 1; i < text.length; i++) {
      const c = text[i];
      if (c === '\\') { i++; continue; }
      if (c !== marker) continue;
      // Do not split a bold marker (`**`) into emphasis.
      if (text[i + 1] === marker) { i++; continue; }
      if (i === start + 1) continue;
      if (marker === '_' && /[A-Za-z0-9]/.test(text[i + 1] || '')) continue;
      if (/\s/.test(text[i - 1] || '')) continue;
      return i;
    }
    return -1;
  }
  function mdTrimUrl(url) {
    let out = url;
    while (out && /[.,;:!?]/.test(out.at(-1))) out = out.slice(0, -1);
    while (out.endsWith(')') && (out.split(')').length - 1) > (out.split('(').length - 1)) out = out.slice(0, -1);
    return out;
  }
  function mdAnchor(url, label, plain = false) {
    const safe = /^(https?:\/\/|mailto:)/i.test(url) ? url : '';
    const node = document.createElement(safe ? 'a' : 'span');
    node.className = 'md-link';
    if (plain) node.textContent = label || url;
    else appendInline(node, label || url);
    if (safe) {
      node.href = safe;
      node.title = t('copyLink');
      node.dataset.i18nTitle = 'copyLink';
      node.addEventListener('click', event => { event.preventDefault(); copyText(safe, 'linkCopied'); });
    }
    return node;
  }
  function appendInline(parent, text) {
    let i = 0, plain = '';
    const flush = () => { if (plain) { parent.append(plain); plain = ''; } };
    while (i < text.length) {
      const c = text[i];
      if (c === '\\' && i + 1 < text.length && MD_ESCAPABLE.includes(text[i + 1])) { plain += text[i + 1]; i += 2; continue; }
      if (c === '\n') { flush(); parent.append(document.createElement('br')); i++; continue; }
      if (c === '`') {
        let run = 1; while (text[i + run] === '`') run++;
        const fence = '`'.repeat(run);
        let close = text.indexOf(fence, i + run);
        while (close >= 0 && text[close + run] === '`') close = text.indexOf(fence, close + run + 1);
        if (close > i + run) {
          flush();
          const code = document.createElement('code');
          code.textContent = text.slice(i + run, close).replace(/^ /, '').replace(/ $/, '');
          parent.append(code); i = close + run; continue;
        }
      }
      if (c === '[' || (c === '!' && text[i + 1] === '[')) {
        const image = c === '!';
        const labelStart = i + (image ? 2 : 1);
        const close = mdFindBracket(text, labelStart);
        if (close > labelStart && text[close + 1] === '(') {
          const end = text.indexOf(')', close + 2);
          if (end > close + 2) {
            flush();
            const url = (text.slice(close + 2, end).trim().split(/\s+/)[0] || '');
            parent.append(mdAnchor(url, text.slice(labelStart, close), image));
            i = end + 1; continue;
          }
        }
      }
      if (text.startsWith('**', i) || text.startsWith('__', i)) {
        const marker = text.slice(i, i + 2);
        const close = text.indexOf(marker, i + 2);
        if (close > i + 2) {
          flush();
          const strong = document.createElement('strong');
          appendInline(strong, text.slice(i + 2, close));
          parent.append(strong); i = close + 2; continue;
        }
      }
      if (text.startsWith('~~', i)) {
        const close = text.indexOf('~~', i + 2);
        if (close > i + 2) {
          flush();
          const del = document.createElement('del');
          appendInline(del, text.slice(i + 2, close));
          parent.append(del); i = close + 2; continue;
        }
      }
      if (c === '*' || c === '_') {
        const before = i > 0 ? text[i - 1] : '';
        if (!/\s/.test(text[i + 1] || '') && (c === '*' || !/[A-Za-z0-9]/.test(before))) {
          const close = mdEmphasisClose(text, i, c);
          if (close > i + 1) {
            flush();
            const em = document.createElement('em');
            appendInline(em, text.slice(i + 1, close));
            parent.append(em); i = close + 1; continue;
          }
        }
      }
      if ((c === 'h' || c === 'H') && /^https?:\/\//i.test(text.slice(i, i + 8))) {
        const match = /^https?:\/\/[^\s<>"'`]+/i.exec(text.slice(i));
        const url = match ? mdTrimUrl(match[0]) : '';
        if (url.length > 7) { flush(); parent.append(mdAnchor(url, url, true)); i += url.length; continue; }
      }
      plain += c; i++;
    }
    flush();
  }
  function mdCodeBlock(code, lang) {
    const block = document.createElement('div');
    block.className = 'md-code';
    const raw = lang.toLowerCase().replace(/[^a-z0-9+#.-]/g, '');
    const alias = MD_LANG_ALIASES[raw];
    const codeNode = document.createElement('code');
    if (alias === 'html' || alias === 'xml') codeNode.innerHTML = highlightMarkup(code);
    else if (alias === 'vue' || alias === 'svelte') codeNode.innerHTML = highlightSfc(code);
    else if (alias === 'markdown') codeNode.innerHTML = highlightMarkdown(code);
    else if (alias && LANGS[alias]) codeNode.innerHTML = highlightGeneric(code, LANGS[alias]);
    else codeNode.textContent = code;
    const head = document.createElement('div'); head.className = 'md-code-head';
    const label = document.createElement('span'); label.className = 'md-code-lang';
    label.textContent = raw ? (alias ? (LANG_LABELS[alias] || raw.toUpperCase()) : raw.toUpperCase()) : '';
    const copy = document.createElement('button');
    copy.type = 'button'; copy.className = 'md-copy'; copy.dataset.i18n = 'copyCode';
    copy.dataset.i18nTitle = 'copyCode'; copy.dataset.i18nAria = 'copyCode';
    copy.textContent = t('copyCode'); copy.title = t('copyCode'); copy.setAttribute('aria-label', t('copyCode'));
    copy.addEventListener('click', () => copyText(code, 'codeCopied'));
    head.append(label, copy);
    const pre = document.createElement('pre'); pre.className = 'md-pre'; pre.append(codeNode);
    block.append(head, pre);
    return block;
  }
  function mdTable(lines, start) {
    const header = mdSplitRow(lines[start]);
    const aligns = mdTableAligns(lines[start + 1]) || [];
    const table = document.createElement('table');
    const thead = document.createElement('thead');
    const headRow = document.createElement('tr');
    header.forEach((cell, index) => {
      const th = document.createElement('th');
      if (aligns[index]) th.style.textAlign = aligns[index];
      appendInline(th, cell);
      headRow.append(th);
    });
    thead.append(headRow); table.append(thead);
    let i = start + 2;
    const body = document.createElement('tbody');
    while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
      const cells = mdSplitRow(lines[i]);
      const row = document.createElement('tr');
      for (let index = 0; index < header.length; index++) {
        const td = document.createElement('td');
        if (aligns[index]) td.style.textAlign = aligns[index];
        appendInline(td, cells[index] ?? '');
        row.append(td);
      }
      body.append(row); i++;
    }
    if (body.childElementCount) table.append(body);
    const wrap = document.createElement('div'); wrap.className = 'md-table'; wrap.append(table);
    return { node: wrap, next: i };
  }
  function mdList(lines, start) {
    const first = mdListMarker(lines[start]);
    const ordered = first.ordered;
    const base = first.indent;
    const list = document.createElement(ordered ? 'ol' : 'ul');
    if (ordered) {
      const number = parseInt(first.marker, 10);
      if (number > 1) list.start = number;
    }
    let i = start;
    while (i < lines.length) {
      const marker = mdListMarker(lines[i]);
      if (!marker || marker.indent !== base || marker.ordered !== ordered) break;
      const item = { text: marker.text, extra: [] };
      i++;
      while (i < lines.length) {
        const line = lines[i];
        if (!line.trim()) {
          let next = i + 1;
          while (next < lines.length && !lines[next].trim()) next++;
          const follow = next < lines.length ? mdListMarker(lines[next]) : null;
          const nextIndent = next < lines.length ? lines[next].match(/^ */)[0].length : 0;
          if (next < lines.length && (nextIndent > base || (follow && follow.indent > base))) { item.extra.push(''); i++; continue; }
          break;
        }
        const indent = line.match(/^ */)[0].length;
        if (indent > base) { item.extra.push(line); i++; continue; }
        if (mdListMarker(line)) break;
        item.text += '\n' + line.trim(); i++;
      }
      const li = document.createElement('li');
      const task = /^\[([ xX])\][ \t]+/.exec(item.text);
      if (task) {
        const box = document.createElement('span');
        box.className = 'md-task' + (task[1].toLowerCase() === 'x' ? ' done' : '');
        box.textContent = task[1].toLowerCase() === 'x' ? '☑' : '☐';
        box.setAttribute('aria-hidden', 'true');
        li.append(box);
        appendInline(li, item.text.slice(task[0].length));
      } else {
        appendInline(li, item.text);
      }
      if (item.extra.length) {
        const indents = item.extra.filter(extra => extra.trim()).map(extra => extra.match(/^ */)[0].length);
        const strip = indents.length ? Math.min(...indents) : 0;
        const nestedLines = item.extra.map(extra => extra.slice(Math.min(strip, extra.match(/^ */)[0].length)));
        li.append(...mdBlocks(nestedLines.join('\n')));
      }
      list.append(li);
      continue;
    }
    return { node: list, next: i };
  }
  function mdBlockStart(lines, index) {
    const line = lines[index];
    if (!line.trim() || mdFenceOpen(line) || mdHr(line) || mdListMarker(line)) return true;
    if (/^ {0,3}#{1,6}(?:[ \t]|$)/.test(line) || /^ {0,3}>/.test(line)) return true;
    return line.includes('|') && index + 1 < lines.length && !!mdTableAligns(lines[index + 1]);
  }
  function mdBlocks(text) {
    const lines = text.replace(/\r\n?/g, '\n').split('\n');
    const nodes = [];
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      if (!line.trim()) { i++; continue; }
      const fence = mdFenceOpen(line);
      if (fence) {
        const body = [];
        let closed = false;
        i++;
        while (i < lines.length) {
          if (mdFenceClose(lines[i], fence.marker, fence.length)) { closed = true; i++; break; }
          body.push(lines[i]); i++;
        }
        nodes.push(mdCodeBlock(body.join('\n'), fence.lang));
        continue;
      }
      const heading = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?[ \t]*$/.exec(line);
      if (heading) {
        const node = document.createElement('h' + heading[1].length);
        appendInline(node, (heading[2] || '').replace(/[ \t]+#+[ \t]*$/, ''));
        nodes.push(node); i++; continue;
      }
      if (mdHr(line)) { nodes.push(document.createElement('hr')); i++; continue; }
      if (/^ {0,3}>/.test(line)) {
        const inner = [];
        while (i < lines.length && /^ {0,3}>/.test(lines[i])) { inner.push(lines[i].replace(/^ {0,3}>[ \t]?/, '')); i++; }
        while (i < lines.length && lines[i].trim() && !mdBlockStart(lines, i)) { inner.push(lines[i]); i++; }
        const quote = document.createElement('blockquote');
        quote.append(...mdBlocks(inner.join('\n')));
        nodes.push(quote); continue;
      }
      if (mdListMarker(line)) { const result = mdList(lines, i); nodes.push(result.node); i = result.next; continue; }
      if (line.includes('|') && i + 1 < lines.length && mdTableAligns(lines[i + 1])) {
        const result = mdTable(lines, i); nodes.push(result.node); i = result.next; continue;
      }
      const paragraph = [line];
      i++;
      while (i < lines.length && lines[i].trim() && !mdBlockStart(lines, i)) { paragraph.push(lines[i]); i++; }
      const p = document.createElement('p');
      appendInline(p, paragraph.join('\n'));
      nodes.push(p);
    }
    return nodes;
  }
  function renderMarkdown(bubble, text) {
    bubble.classList.add('markdown');
    bubble.replaceChildren();
    if (!text) return;
    let nodes = null;
    if (text.length <= MD_MAX) {
      try { nodes = mdBlocks(text); } catch { nodes = null; }
    }
    if (nodes) { bubble.append(...nodes); return; }
    const pre = document.createElement('pre');
    pre.className = 'md-plain'; pre.textContent = text;
    bubble.append(pre);
  }
  // Streaming text arrives in many small deltas; rebuilding the DOM at most
  // every 32 ms keeps long replies smooth. The final render is always flushed.
  function streamMarkdown(bubble, text) {
    bubble._mdText = text;
    const now = performance.now();
    if (!bubble._mdDue || now >= bubble._mdDue) {
      bubble._mdDue = now + MD_RENDER_MS;
      renderMarkdown(bubble, text);
      return;
    }
    if (bubble._mdTimer) return;
    bubble._mdTimer = setTimeout(() => {
      bubble._mdTimer = null;
      bubble._mdDue = performance.now() + MD_RENDER_MS;
      renderMarkdown(bubble, bubble._mdText || '');
      $('messages').scrollTop = $('messages').scrollHeight;
    }, Math.max(0, bubble._mdDue - now));
  }
  function flushMarkdown(bubble) {
    if (!bubble) return;
    if (bubble._mdTimer) { clearTimeout(bubble._mdTimer); bubble._mdTimer = null; }
    if (typeof bubble._mdText === 'string') renderMarkdown(bubble, bubble._mdText);
  }
  // "Worked for 11m 3s · done 10:28 AM" under a completed assistant reply.
  function formatDuration(ms, minimum = 1) {
    const total = Math.max(minimum, Math.round((Number(ms) || 0) / 1000));
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor((total % 3600) / 60);
    const seconds = total % 60;
    if (language === 'zh') {
      if (hours) return `${hours}小时${minutes}分`;
      if (minutes) return `${minutes}分${seconds}秒`;
      return `${seconds}秒`;
    }
    if (hours) return `${hours}h ${minutes}m`;
    if (minutes) return `${minutes}m ${seconds}s`;
    return `${seconds}s`;
  }
  function formatClock(ms) {
    const date = new Date(Number(ms) || Date.now());
    try {
      return new Intl.DateTimeFormat(language === 'zh' ? 'zh-CN' : 'en-US', {
        hour: 'numeric', minute: '2-digit', hour12: true,
      }).format(date);
    } catch {
      return date.toLocaleTimeString();
    }
  }
  function renderMessageMeta(meta) {
    const duration = Number(meta.dataset.duration) || 0;
    const done = Number(meta.dataset.done) || Date.now();
    meta.textContent = '✳ ' + t('workedFor', { duration: formatDuration(duration), time: formatClock(done) });
  }
  function appendMessageMeta(body, duration, done) {
    if (!body || !Number(done)) return null;
    const meta = document.createElement('div');
    meta.className = 'message-meta';
    meta.dataset.duration = String(Math.max(0, Number(duration) || 0));
    meta.dataset.done = String(Number(done));
    renderMessageMeta(meta);
    body.append(meta);
    return meta;
  }
  function finishReplyMeta(bubble, duration, done) {
    if (!bubble || !bubble._body) return;
    bubble._body.querySelectorAll('.message-meta.live').forEach(node => node.remove());
    if (bubble._body.querySelector('.message-meta')) return;
    appendMessageMeta(bubble._body, duration, done);
  }
  function refreshMessageMetas() {
    document.querySelectorAll('.message-meta[data-done]').forEach(renderMessageMeta);
  }
  // While a turn runs, a live line reads "✳ Boondoggling… (13m 19s · ↓ 27.1k tokens)".
  const LIVE_VERBS = {
    en: ['Boondoggling', 'Clacking', 'Cogitating', 'Noodling', 'Puttering', 'Ruminating', 'Scheming', 'Swooping', 'Tinkering', 'Wrangling'],
    zh: ['捣鼓中', '敲打中', '推敲中', '琢磨中', '盘算中', '梳理中', '打磨中', '编织中'],
  };
  function liveVerb(elapsed) {
    const list = LIVE_VERBS[language] || LIVE_VERBS.en;
    return list[Math.floor(Math.max(0, elapsed) / 5000) % list.length];
  }
  function formatTokens(value) {
    const count = Math.max(0, Math.round(Number(value) || 0));
    if (count >= 1000000) return (count / 1000000).toFixed(1).replace(/\.0$/, '') + 'm';
    if (count >= 1000) return (count / 1000).toFixed(1).replace(/\.0$/, '') + 'k';
    return String(count);
  }
  function renderLiveMeta(meta) {
    const started = Number(meta.dataset.started) || Date.now();
    const elapsed = Math.max(0, Date.now() - started);
    const tokens = state.usage.input + state.usage.output;
    meta.replaceChildren();
    const star = document.createElement('span'); star.className = 'live-star'; star.textContent = '✳';
    const verb = document.createElement('span'); verb.className = 'live-verb'; verb.textContent = liveVerb(elapsed) + '…';
    const metrics = document.createElement('span'); metrics.className = 'live-metrics';
    metrics.textContent = tokens > 0
      ? t('liveMetrics', { duration: formatDuration(elapsed, 0), tokens: formatTokens(tokens) })
      : t('liveDuration', { duration: formatDuration(elapsed, 0) });
    meta.append(star, verb, metrics);
  }
  function appendLiveMeta(body, started) {
    if (!body || !Number(started)) return null;
    const meta = document.createElement('div');
    meta.className = 'message-meta live';
    meta.dataset.started = String(Number(started));
    // Updated every second; hide it from assistive tech so it is not re-announced.
    meta.setAttribute('aria-hidden', 'true');
    renderLiveMeta(meta);
    body.append(meta);
    return meta;
  }
  function refreshLiveMetas() {
    document.querySelectorAll('.message-meta.live').forEach(renderLiveMeta);
  }
  function startLiveTicker() {
    stopLiveTicker();
    state.liveTicker = setInterval(refreshLiveMetas, 1000);
  }
  function stopLiveTicker() {
    if (state.liveTicker) { clearInterval(state.liveTicker); state.liveTicker = null; }
  }
  function brandImg() {
    const img = document.createElement('img');
    img.src = 'brand.svg';
    img.alt = '';
    return img;
  }
  function message(role, text, id = null, attachments = []) {
    document.querySelector('.welcome')?.remove();
    const row = document.createElement('div'); row.className = 'message ' + role;
    if (id !== null && id !== undefined) row.dataset.messageId = String(id);
    const avatar = document.createElement('div'); avatar.className = 'message-avatar';
    if (role === 'user') avatar.append(avatarNode());
    else { avatar.classList.add('branded'); avatar.append(brandImg()); }
    const bubble = document.createElement('div'); bubble.className = 'bubble';
    let body = bubble;
    if (role === 'assistant') {
      renderMarkdown(bubble, text);
      // Keep the Markdown source so the reply menu can copy it verbatim and
      // reuse it as a prompt after a restart, when only rendered DOM exists.
      bubble._mdText = text;
      body = document.createElement('div'); body.className = 'message-body';
      body.append(bubble);
    } else if (Array.isArray(attachments) && attachments.length) {
      if (text) bubble.append(document.createTextNode(text));
      bubble.append(messageAttachments(attachments));
    } else {
      bubble.textContent = text;
    }
    bubble._body = body;
    row.append(avatar, body); $('messages').append(row); $('messages').scrollTop = $('messages').scrollHeight; return bubble;
  }
  // --- Tool calls -----------------------------------------------------------
  const TOOL_STATUS_LABEL = {
    waiting: 'toolWaiting', running: 'toolRunning', done: 'toolDone',
    failed: 'toolFailed', denied: 'toolDenied',
  };
  function toolDetail(tool) {
    const input = tool && tool.input && typeof tool.input === 'object' ? tool.input : {};
    return String(input.command ?? input.path ?? input.pattern ?? input.query ?? input.skill ?? '').trim();
  }
  function setToolStatus(card, status) {
    card.row.dataset.status = status;
    card.status.textContent = t(TOOL_STATUS_LABEL[status] || 'toolRunning');
  }
  function setToolOutput(card, text) {
    const value = String(text ?? '');
    card.output.textContent = value.length > 20000 ? value.slice(0, 20000) + '\n…' : value;
    card.output.hidden = !value;
  }
  // One card per tool call. Live events and reloaded history share it, so a
  // result updates the card its request created.
  function createToolCard(tool, status, host = null) {
    const id = String(tool?.id || '');
    const existing = id ? state.toolCards.get(id) : null;
    if (existing) return existing;
    const row = document.createElement('div');
    row.className = 'tool-call';
    const head = document.createElement('div');
    head.className = 'tool-head';
    const dot = document.createElement('span'); dot.className = 'tool-dot';
    const name = document.createElement('span'); name.className = 'tool-name';
    name.textContent = String(tool?.name || 'Tool');
    head.append(dot, name);
    const toolName = String(tool?.name || '');
    const badge = toolName.startsWith('mcp__') ? t('mcpBadge') : (toolName === 'Skill' ? t('skillBadge') : '');
    if (badge) {
      const tag = document.createElement('span'); tag.className = 'tool-badge'; tag.textContent = badge;
      head.append(tag);
    }
    const detail = toolDetail(tool);
    if (detail) {
      const code = document.createElement('code'); code.className = 'tool-detail';
      code.textContent = detail;
      head.append(code);
    }
    const statusNode = document.createElement('span'); statusNode.className = 'tool-status';
    head.append(statusNode);
    const output = document.createElement('pre'); output.className = 'tool-output'; output.hidden = true;
    const actions = document.createElement('div'); actions.className = 'tool-actions';
    row.append(head, output, actions);
    const card = { row, output, actions, status: statusNode };
    setToolStatus(card, status);
    (host || $('messages')).append(row);
    if (id) state.toolCards.set(id, card);
    $('messages').scrollTop = $('messages').scrollHeight;
    return card;
  }
  function approveTool(card, tool, approved) {
    card.actions.replaceChildren();
    setToolStatus(card, approved ? 'running' : 'denied');
    invoke('approve_tool', { toolId: String(tool.id), approved }).catch(error => notify(error));
  }
  function askToolApproval(card, tool) {
    if (card.actions.childElementCount) return;
    const allow = document.createElement('button');
    allow.className = 'primary small';
    allow.textContent = t('toolApprove');
    allow.addEventListener('click', () => approveTool(card, tool, true));
    const deny = document.createElement('button');
    deny.className = 'outline-button';
    deny.textContent = t('toolDeny');
    deny.addEventListener('click', () => approveTool(card, tool, false));
    card.actions.append(allow, deny);
  }
  // Popup for approvals that arrive while the app is in the background: the
  // taskbar button flashes and this dialog offers the choice without the user
  // hunting for the tool card in the chat.
  function closeApprovalDialog() {
    document.getElementById('approval-dialog')?.remove();
  }
  function showApprovalDialog(card, tool) {
    closeApprovalDialog();
    const overlay = document.createElement('div');
    overlay.className = 'approval-overlay';
    overlay.id = 'approval-dialog';
    const dialog = document.createElement('div');
    dialog.className = 'approval-dialog';
    dialog.setAttribute('role', 'dialog');
    dialog.setAttribute('aria-modal', 'true');
    dialog.setAttribute('aria-label', t('approvalTitle'));
    const title = document.createElement('h3');
    title.textContent = t('approvalTitle');
    const hint = document.createElement('p');
    hint.className = 'approval-hint';
    hint.textContent = t('approvalHint');
    const body = document.createElement('div');
    body.className = 'approval-body';
    const name = document.createElement('strong');
    name.className = 'approval-tool-name';
    name.textContent = String(tool.name || 'Tool');
    body.append(name);
    const detail = toolDetail(tool);
    if (detail) {
      const code = document.createElement('code');
      code.className = 'approval-command';
      code.textContent = detail;
      body.append(code);
    }
    const actions = document.createElement('div');
    actions.className = 'approval-actions';
    const later = document.createElement('button');
    later.type = 'button';
    later.className = 'outline-button';
    later.textContent = t('approvalLater');
    later.addEventListener('click', closeApprovalDialog);
    const deny = document.createElement('button');
    deny.type = 'button';
    deny.className = 'outline-button';
    deny.textContent = t('toolDeny');
    deny.addEventListener('click', () => {
      closeApprovalDialog();
      approveTool(card, tool, false);
    });
    const allow = document.createElement('button');
    allow.type = 'button';
    allow.className = 'primary small';
    allow.textContent = t('toolApprove');
    allow.addEventListener('click', () => {
      closeApprovalDialog();
      approveTool(card, tool, true);
    });
    actions.append(later, deny, allow);
    dialog.append(title, hint, body, actions);
    overlay.append(dialog);
    document.body.append(overlay);
    allow.focus();
  }
  // Ends the streaming bubble so text after a tool call starts a fresh one.
  function finishReplySegment() {
    if (!state.reply) return;
    flushMarkdown(state.reply);
    state.reply._body?.querySelectorAll('.message-meta.live').forEach(node => node.remove());
    state.lastBubble = state.reply;
    state.reply = null;
  }
  function parseToolBlocks(raw) {
    if (typeof raw !== 'string' || !raw.trim()) return [];
    try {
      const list = JSON.parse(raw);
      return Array.isArray(list) ? list : [];
    } catch { return []; }
  }
  // Stored blocks use the provider's externally tagged shape
  // (`{"ToolUse": {...}}`); a `type` field is accepted too.
  function toolBlock(block, name) {
    if (!block || typeof block !== 'object') return null;
    if (block[name] && typeof block[name] === 'object') return block[name];
    return block.type === (name === 'ToolUse' ? 'tool_use' : 'tool_result') ? block : null;
  }
  function renderStoredTools(host, raw) {
    const pending = new Map();
    for (const block of parseToolBlocks(raw)) {
      const use = toolBlock(block, 'ToolUse');
      if (use) {
        pending.set(
          String(use.id),
          createToolCard({ id: use.id, name: use.name, input: use.input }, 'running', host),
        );
        continue;
      }
      const result = toolBlock(block, 'ToolResult');
      const card = result ? pending.get(String(result.tool_use_id)) : null;
      if (!card) continue;
      const text = String(result.content ?? '');
      setToolOutput(card, text);
      setToolStatus(card, /denied/i.test(text) ? 'denied' : result.is_error ? 'failed' : 'done');
    }
  }
  // An assistant-shaped placeholder shown while the model is working and no
  // text has arrived yet, so a slow request never looks like a lost message.
  function showTyping() {
    clearTyping();
    document.querySelector('.welcome')?.remove();
    const row = document.createElement('div');
    row.className = 'message assistant loading';
    row.setAttribute('role', 'status');
    row.setAttribute('aria-live', 'polite');
    const avatar = document.createElement('div'); avatar.className = 'message-avatar branded'; avatar.append(brandImg());
    const bubble = document.createElement('div'); bubble.className = 'bubble typing-bubble';
    const dots = document.createElement('span'); dots.className = 'typing-dots'; dots.setAttribute('aria-hidden', 'true');
    for (let index = 0; index < 3; index++) dots.append(document.createElement('span'));
    const label = document.createElement('span'); label.className = 'typing-label'; label.textContent = t('thinking');
    bubble.append(dots, label);
    const body = document.createElement('div'); body.className = 'message-body';
    body.append(bubble);
    appendLiveMeta(body, state.turnStarted || Date.now());
    row.append(avatar, body);
    $('messages').append(row); $('messages').scrollTop = $('messages').scrollHeight;
    state.typingNode = row;
  }
  function clearTyping() {
    if (!state.typingNode) return;
    state.typingNode.remove(); state.typingNode = null;
  }
  function welcomeNode() {
    if (!welcomeTemplate) return null;
    const node = welcomeTemplate.cloneNode(true);
    node.querySelectorAll('[data-i18n]').forEach(element => { element.textContent = t(element.dataset.i18n); });
    return node;
  }
  function compactionNotice(text, summary, pending = false) {
    const row = document.createElement('div');
    row.className = 'conversation-notice' + (pending ? ' pending' : '');
    const label = document.createElement('span'); label.className = 'notice-label'; label.textContent = text;
    row.append(label);
    if (summary) {
      const details = document.createElement('details');
      const toggle = document.createElement('summary'); toggle.textContent = t('viewSummary');
      const body = document.createElement('pre'); body.textContent = summary;
      details.append(toggle, body); row.append(details);
    }
    $('messages').append(row);
    $('messages').scrollTop = $('messages').scrollHeight;
    return row;
  }
  // Renders one project's persisted conversation. Messages are kept in full
  // locally; a stored summary marks where older turns were compressed for the
  // model.
  function renderConversation(conversation) {
    const host = $('messages');
    host.replaceChildren();
    state.reply = null; state.compactingNode = null; state.typingNode = null;
    state.turnAnchor = null; state.lastBubble = null; state.toolCards.clear();
    const data = conversation && Array.isArray(conversation.messages)
      ? conversation
      : { summary: '', summary_upto: 0, messages: [] };
    state.conversation = data;
    const summary = typeof data.summary === 'string' ? data.summary : '';
    const cutoff = Number(data.summary_upto) || 0;
    let boundary = false;
    let lastUserAt = 0;
    for (const entry of data.messages) {
      if (!boundary && summary && Number(entry.id) > cutoff) {
        compactionNotice(t('compacted'), summary); boundary = true;
      }
      if (entry.role === 'assistant') {
        const content = String(entry.content ?? '');
        const bubble = message('assistant', content, entry.id, entry.attachments);
        // A turn that only called tools has no text of its own; the cards
        // below the avatar carry everything, so the empty bubble is hidden.
        if (!content && parseToolBlocks(entry.blocks).length) bubble.hidden = true;
        renderStoredTools(bubble._body, entry.blocks);
        const done = Number(entry.created_at) || 0;
        // Legacy rows have no timestamp; without the prompting user message
        // there is no duration to show, so those replies stay bare.
        if (done && lastUserAt && done >= lastUserAt) {
          appendMessageMeta(bubble._body, (done - lastUserAt) * 1000, done * 1000);
        }
      } else {
        lastUserAt = Number(entry.created_at) || 0;
        message('user', String(entry.content ?? ''), entry.id, entry.attachments);
      }
    }
    if (!boundary && summary) compactionNotice(t('compacted'), summary);
    if (!host.childElementCount) { const welcome = welcomeNode(); if (welcome) host.append(welcome); }
    host.scrollTop = host.scrollHeight;
  }
  function setSending(value) {
    const wasSending = state.sending;
    state.sending = value;
    const send = $('send-button');
    // While a turn streams the same button stops it, so it stays clickable;
    // the arrow turns into a stop square (or a spinner once stopping).
    if (value && !wasSending) send.dataset.stopping = '';
    const stopping = value && send.dataset.stopping === 'true';
    send.disabled = false;
    send.classList.toggle('loading', value);
    send.classList.toggle('stopping', value && !stopping);
    const label = t(value ? 'stopGenerating' : 'sendMessage');
    send.title = label;
    send.setAttribute('aria-label', label);
    send.setAttribute('aria-busy', value ? 'true' : 'false');
    $('messages').setAttribute('aria-busy', value ? 'true' : 'false');
    if (value) { showTyping(); startLiveTicker(); } else { clearTyping(); stopLiveTicker(); }
  }
  // A click on the send button while a turn runs asks the backend to stop.
  async function stopTurn() {
    if (!state.sending) return;
    const send = $('send-button');
    if (send.dataset.stopping === 'true') return;
    send.dataset.stopping = 'true';
    send.classList.remove('stopping');
    send.classList.add('loading');
    try { await invoke('stop_turn'); }
    catch (error) { send.dataset.stopping = ''; send.classList.add('stopping'); notify(error); }
  }
  function handleTurn(event) {
    const payload = event.payload || {}; const type = String(payload.type || '').toLowerCase();
    if (type === 'compacting') {
      state.compactingNode?.remove();
      state.compactingNode = compactionNotice(t('compacting'), '', true);
      return;
    }
    if (type === 'compacted') {
      state.compactingNode?.remove(); state.compactingNode = null;
      compactionNotice(t('compacted'), typeof payload.text === 'string' ? payload.text : '');
      return;
    }
    if (type === 'compaction_failed') {
      state.compactingNode?.remove(); state.compactingNode = null;
      notify(t('compactionFailed'));
      return;
    }
    if (type === 'usage') {
      const input = Number(payload.input_tokens);
      const output = Number(payload.output_tokens);
      if (Number.isFinite(input) && input > 0) state.usage.input = input;
      if (Number.isFinite(output) && output > 0) state.usage.output = Math.max(state.usage.output, output);
      refreshLiveMetas();
      return;
    }
    if (['text', 'text_delta', 'delta', 'assistant', 'assistant_delta', 'content', 'content_delta', 'message'].includes(type) && typeof payload.text === 'string') {
      clearTyping();
      if (!state.reply) {
        state.reply = message('assistant', '');
        if (!state.turnAnchor) state.turnAnchor = state.reply;
        state.lastBubble = state.reply;
        appendLiveMeta(state.reply._body, state.turnStarted || Date.now());
      }
      streamMarkdown(state.reply, (state.reply._mdText || '') + payload.text);
      $('messages').scrollTop = $('messages').scrollHeight;
    }
    if (type === 'tool_request' && payload.tool) {
      clearTyping();
      finishReplySegment();
      const card = createToolCard(payload.tool, payload.tool.requires_approval ? 'waiting' : 'running');
      if (payload.tool.requires_approval) {
        askToolApproval(card, payload.tool);
        // Away from the app: flash the taskbar button and offer the choice in
        // a popup instead of silently waiting for the chat buttons.
        if (!document.hasFocus()) {
          invoke('request_attention').catch(() => {});
          showApprovalDialog(card, payload.tool);
        }
      }
      else if (card.row.dataset.status !== 'running') setToolStatus(card, 'running');
      return;
    }
    if (type === 'tool_result' && payload.tool) {
      finishReplySegment();
      closeApprovalDialog();
      const card = createToolCard(payload.tool, payload.tool.is_error ? 'failed' : 'done');
      card.actions.replaceChildren();
      setToolOutput(card, payload.tool.output);
      setToolStatus(card, payload.tool.is_error ? 'failed' : 'done');
      $('messages').scrollTop = $('messages').scrollHeight;
      return;
    }
    if (type === 'tool_denied' && payload.tool) {
      finishReplySegment();
      closeApprovalDialog();
      const card = createToolCard(payload.tool, 'denied');
      card.actions.replaceChildren();
      setToolStatus(card, 'denied');
      return;
    }
    if (['error', 'failed'].includes(type)) {
      closeApprovalDialog();
      flushMarkdown(state.reply);
      state.reply?._body?.querySelectorAll('.message-meta.live').forEach(node => node.remove());
      notify(payload.text || t('requestFailed')); setSending(false); state.reply = null;
      state.turnAnchor = null; state.lastBubble = null; state.turnStarted = 0;
      refreshTokenTotals();
    }
    if (['done', 'complete', 'completed', 'turn_end', 'turn_complete', 'turn_completed', 'end', 'finished', 'stopped'].includes(type)) {
      closeApprovalDialog();
      state.compactingNode?.remove(); state.compactingNode = null;
      if (type === 'stopped') notify(t('generationStopped'), 2500);
      const done = Date.now();
      const anchor = state.turnAnchor || state.reply;
      const last = state.reply || state.lastBubble || anchor;
      // The backend stores the whole turn, tools included, as one row;
      // remember its id so the reply menu can regenerate this turn.
      const messageId = Number(payload.message_id);
      if (anchor && Number.isSafeInteger(messageId) && messageId > 0) {
        anchor.closest('.message').dataset.messageId = String(messageId);
      }
      if (last) finishReplyMeta(last, done - (state.turnStarted || done), done);
      flushMarkdown(state.reply);
      setSending(false); state.reply = null; state.turnAnchor = null; state.lastBubble = null; state.turnStarted = 0;
      refreshTokenTotals();
    }
  }
  $('prompt-form').addEventListener('submit', async event => {
    event.preventDefault();
    const prompt = $('prompt').value.trim();
    const attachments = state.attachments.slice();
    if ((!prompt && !attachments.length) || state.sending) return;
    closeMentionMenu();
    closeSlashMenu();
    const userBubble = message('user', prompt, null, attachments);
    $('prompt').value = ''; state.reply = null; state.turnAnchor = null; state.lastBubble = null; state.toolCards.clear(); state.usage = { input: 0, output: 0 }; state.turnStarted = Date.now(); setSending(true); autoGrowPrompt();
    try {
      const messageId = await invoke('send_prompt', { prompt, mode: state.mode, appMode: state.appMode, model: state.modelChoice || null, attachments, agent: state.agentInstructions.trim() || null });
      const row = userBubble.closest('.message');
      if (row && messageId !== null && messageId !== undefined) row.dataset.messageId = String(messageId);
      state.attachments = []; state.mentionPaths.clear(); renderAttachments();
    }
    catch (error) { setSending(false); state.reply = null; state.turnStarted = 0; notify(error); }
  });
  $('send-button').addEventListener('click', event => {
    if (!state.sending) return;
    event.preventDefault();
    stopTurn();
  });
  $('prompt').addEventListener('paste', event => {
    const clipboard = event.clipboardData;
    if (!clipboard) return;
    const files = Array.from(clipboard.items || [])
      .filter(item => item.kind === 'file')
      .map(item => item.getAsFile())
      .filter(Boolean);
    if (!files.length) return;
    event.preventDefault();
    files.forEach(file => {
      attachmentFromFile(file)
        .then(addAttachment)
        .catch(error => notify(error));
    });
  });
  $('attach-button').addEventListener('click', async () => {
    try {
      const tauri = window.__TAURI__;
      if (!tauri?.dialog?.open) throw new Error(t('cannotOpenDialog'));
      const picked = await tauri.dialog.open({ multiple: true, title: t('attachFiles') });
      const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
      for (const path of paths) {
        try {
          const attachment = await invoke('read_attachment', { path });
          if (!addAttachment(attachment)) break;
        } catch (error) { notify(error); }
      }
    } catch (error) { notify(error); }
  });
  // --- Composer controls ----------------------------------------------------
  const COMPOSER_EXPANDED_KEY = 'muxi.composerExpanded';
  let dictation = false;
  /// Bumped whenever a session starts or is cancelled, so a late reply from
  /// the previous session cannot touch the composer.
  let dictationSession = 0;
  let readAloudActive = false;
  function savedComposerExpanded() {
    try { return localStorage.getItem(COMPOSER_EXPANDED_KEY) === 'true'; } catch { return false; }
  }
  function autoGrowPrompt() {
    const input = $('prompt');
    const expanded = $('prompt-form').classList.contains('expanded');
    const min = expanded ? 160 : 58;
    const max = expanded ? 360 : 180;
    input.style.height = 'auto';
    const height = Math.max(min, Math.min(input.scrollHeight, max));
    input.style.height = `${height}px`;
    input.style.overflowY = input.scrollHeight > max ? 'auto' : 'hidden';
  }
  function setExpandButton(expanded) {
    const button = $('expand-composer');
    const label = t(expanded ? 'collapseComposer' : 'expandComposer');
    button.classList.toggle('active', expanded);
    button.setAttribute('aria-pressed', String(expanded));
    button.title = label;
    button.setAttribute('aria-label', label);
  }
  function applyComposerExpanded(expanded) {
    $('prompt-form').classList.toggle('expanded', expanded);
    setExpandButton(expanded);
    autoGrowPrompt();
  }
  function updateComposerControlLabels() {
    setExpandButton($('prompt-form').classList.contains('expanded'));
    const send = $('send-button');
    const sendLabel = t(state.sending ? 'stopGenerating' : 'sendMessage');
    send.title = sendLabel;
    send.setAttribute('aria-label', sendLabel);
    const voice = $('voice-button');
    if (dictation) {
      voice.title = t('voiceListening');
      voice.setAttribute('aria-label', voice.title);
    }
    const read = $('read-aloud');
    if (readAloudActive) {
      read.title = t('readAloudStop');
      read.setAttribute('aria-label', read.title);
    }
  }
  $('expand-composer').addEventListener('click', () => {
    const expanded = !$('prompt-form').classList.contains('expanded');
    applyComposerExpanded(expanded);
    try { localStorage.setItem(COMPOSER_EXPANDED_KEY, String(expanded)); } catch {}
  });
  // Voice dictation runs on the Windows speech recogniser through the backend.
  // The Web Speech API cannot work inside WebView2 — the page has no access to
  // the browser speech service, so `SpeechRecognition` always errors out.
  function setDictationState(active) {
    const button = $('voice-button');
    button.classList.toggle('listening', active);
    button.setAttribute('aria-pressed', String(active));
    button.title = t(active ? 'voiceListening' : 'voiceInput');
    button.setAttribute('aria-label', button.title);
  }
  function voiceErrorMessage(code) {
    if (code.startsWith('mic_denied')) return t(IS_MAC ? 'voiceMicDeniedMac' : 'voiceMicDenied');
    if (code.startsWith('no_microphone')) return t('voiceNoMic');
    if (code.startsWith('unsupported_language')) return t(IS_MAC ? 'voiceLangUnsupportedMac' : 'voiceLangUnsupported');
    if (code.startsWith('speech_consent')) return t(IS_MAC ? 'voiceSpeechConsentMac' : 'voiceSpeechConsent');
    if (code.startsWith('no_speech')) return t('voiceNoSpeech');
    return code.startsWith('failed') ? `${t('voiceError')} (${code})` : t('voiceError');
  }
  function finishDictation(session) {
    if (session !== dictationSession) return;
    dictation = false;
    setDictationState(false);
    autoGrowPrompt();
  }
  function stopDictation() {
    if (!dictation) return;
    dictationSession += 1;
    dictation = false;
    setDictationState(false);
    invoke('voice_cancel').catch(() => {});
    autoGrowPrompt();
    $('prompt').focus();
  }
  async function toggleDictation() {
    if (state.sending) return;
    if (dictation) { stopDictation(); return; }
    const input = $('prompt');
    const prefix = input.value;
    const session = ++dictationSession;
    dictation = true;
    setDictationState(true);
    input.focus();
    try {
      const text = String((await invoke('voice_listen', { lang: voiceLanguage() })) ?? '').trim();
      if (session !== dictationSession) return;
      if (!text) { notify(t('voiceNoSpeech')); return; }
      const separator = prefix && !/\s$/.test(prefix) ? ' ' : '';
      input.value = `${prefix}${separator}${text}`;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    } catch (error) {
      if (session !== dictationSession) return;
      const code = String(error?.message ?? error);
      console.warn('voice input failed:', code);
      if (!code.startsWith('cancelled')) notify(voiceErrorMessage(code), 9000);
    } finally {
      finishDictation(session);
      if (session === dictationSession) input.focus();
    }
  }
  $('voice-button').addEventListener('click', toggleDictation);
  // Read the latest assistant reply with the system speech synthesiser.
  function setReadAloudState(active) {
    readAloudActive = active;
    const button = $('read-aloud');
    button.classList.toggle('speaking', active);
    button.setAttribute('aria-pressed', String(active));
    button.title = t(active ? 'readAloudStop' : 'readAloud');
    button.setAttribute('aria-label', button.title);
  }
  function toggleReadAloud() {
    const synth = window.speechSynthesis;
    if (!synth || typeof window.SpeechSynthesisUtterance !== 'function') { notify(t('readAloudUnavailable')); return; }
    if (readAloudActive) { synth.cancel(); setReadAloudState(false); return; }
    const bubbles = document.querySelectorAll('.message.assistant:not(.loading) .bubble');
    const text = bubbles.length ? bubbles[bubbles.length - 1].innerText.trim() : '';
    if (!text) { notify(t('nothingToRead')); return; }
    synth.cancel();
    const utterance = new SpeechSynthesisUtterance(text.slice(0, 6000));
    utterance.lang = language === 'zh' ? 'zh-CN' : 'en-US';
    utterance.onend = () => setReadAloudState(false);
    utterance.onerror = () => setReadAloudState(false);
    setReadAloudState(true);
    synth.speak(utterance);
  }
  $('read-aloud').addEventListener('click', toggleReadAloud);
  function updateComposerMenus() {
    updateSlashMenu();
    if (state.slash) { closeMentionMenu(); renderSlashMenu(); }
    else updateMentionMenu();
  }
  $('prompt').addEventListener('input', event => { autoGrowPrompt(); if (!event.isComposing) updateComposerMenus(); });
  $('prompt').addEventListener('click', updateComposerMenus);
  $('prompt').addEventListener('keyup', event => {
    if (!event.isComposing && !['ArrowDown', 'ArrowUp', 'Enter', 'Tab', 'Escape'].includes(event.key)) updateComposerMenus();
  });
  $('prompt').addEventListener('blur', () => {
    setTimeout(() => {
      if (document.activeElement === $('prompt')) return;
      closeSlashMenu();
      closeMentionMenu();
    }, 120);
  });
  $('prompt').addEventListener('keydown', event => {
    if (handleSlashKey(event)) return;
    if (handleMentionKey(event)) return;
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) { event.preventDefault(); $('prompt-form').requestSubmit(); }
  });
  async function openRewind() {
    if (state.sending) { notify(t('waitRewind')); return; }
    $('rewind-list').replaceChildren(); $('apply-rewind').disabled = true; state.selectedCheckpoint = -1;
    $('rewind-dialog').showModal();
    try { const entries = await invoke('rewind_list'); state.checkpoints = Array.isArray(entries) ? entries : []; renderCheckpoints(); }
    catch (error) { state.checkpoints = []; renderCheckpoints(); notify(error); }
  }
  function renderCheckpoints() {
    const list = $('rewind-list'); list.replaceChildren();
    if (!state.checkpoints.length) { const empty = document.createElement('div'); empty.className = 'empty-result'; empty.textContent = t('noCheckpoints'); list.append(empty); return; }
    state.checkpoints.forEach((entry, index) => {
      const button = document.createElement('button'); button.type = 'button'; button.className = 'checkpoint' + (index === state.selectedCheckpoint ? ' selected' : '');
      const title = document.createElement('strong'); title.textContent = entry.prompt || t('untitledCheckpoint');
      const detail = document.createElement('small'); detail.textContent = Array.isArray(entry.files) ? t('checkpointFiles', { n: entry.files.length, files: entry.files.join(t('fileSeparator')) }) : String(entry.files ?? '');
      button.append(title, detail); button.addEventListener('click', () => { state.selectedCheckpoint = index; $('apply-rewind').disabled = false; renderCheckpoints(); }); list.append(button);
    });
  }
  $('rewind-button').addEventListener('click', openRewind);
  $('close-rewind').addEventListener('click', () => $('rewind-dialog').close()); $('cancel-rewind').addEventListener('click', () => $('rewind-dialog').close());
  $('apply-rewind').addEventListener('click', async () => {
    const code = $('rewind-code').checked, conversation = $('rewind-conversation').checked;
    if (!code && !conversation) { notify(t('chooseRestore')); return; }
    if (code && !confirmDiscard()) return;
    const index = state.selectedCheckpoint;
    $('apply-rewind').disabled = true;
    try {
      await invoke('rewind_apply', { index, code, conversation });
      if (code) clearEditor();
      if (conversation) { resetChat(); await refreshWorkspace(); }
      $('rewind-dialog').close();
    }
    catch (error) { notify(error); } finally { $('apply-rewind').disabled = false; }
  });
  async function rewindToMessage(messageId) {
    if (state.sending) { notify(t('waitRewind')); return; }
    try {
      const entries = await invoke('rewind_list');
      const index = (Array.isArray(entries) ? entries : []).findIndex(entry => Number(entry.message_id) === messageId);
      if (index < 0) { notify(t('noCheckpointForMessage')); return; }
      const code = Array.isArray(entries[index].files) && entries[index].files.length > 0;
      if (code && !confirmDiscard()) return;
      await invoke('rewind_apply', { index, code, conversation: true });
      if (code) clearEditor();
      resetChat(); await refreshWorkspace();
      notify(t('rewoundToMessage'), 3000);
    } catch (error) { notify(error); }
  }
  function replySource(row) {
    const bubble = row.querySelector('.bubble');
    if (!bubble) return '';
    // `_mdText` holds the Markdown source; restored replies are rendered from
    // the stored content, so this also works after a restart.
    return typeof bubble._mdText === 'string' ? bubble._mdText : bubble.textContent || '';
  }
  function askWithReply(text) {
    $('prompt').value = text;
    autoGrowPrompt();
    $('prompt').focus();
    $('prompt').setSelectionRange(text.length, text.length);
  }
  // The completed answer produced by this user message, if it is still in the
  // chat. Compression notices between the two rows are skipped.
  function answerAfter(row) {
    for (let node = row.nextElementSibling; node; node = node.nextElementSibling) {
      if (!node.classList?.contains('message')) continue;
      return node.classList.contains('assistant') && !node.classList.contains('loading') ? node : null;
    }
    return null;
  }
  async function regenerateReply(row, messageId) {
    if (state.sending) { notify(t('waitRegenerate')); return; }
    const later = [];
    for (let node = row.nextElementSibling; node; node = node.nextElementSibling) {
      if (node.classList?.contains('message') || node.classList?.contains('conversation-notice') || node.classList?.contains('tool-call')) later.push(node);
    }
    // Replacing an older answer also drops every turn after it; only that case
    // needs confirmation, because a plain regenerate is an expected edit.
    if (later.length && !window.confirm(t('regenerateConfirm'))) return;
    later.forEach(node => node.remove());
    row.remove();
    const target = Number.isSafeInteger(messageId) && messageId > 0 ? messageId : 0;
    state.reply = null; state.turnAnchor = null; state.lastBubble = null; state.toolCards.clear();
    state.usage = { input: 0, output: 0 }; state.turnStarted = Date.now();
    setSending(true);
    try {
      // The backend reuses the prompt that produced this answer and stores a
      // new reply, so no prompt text or attachments are sent here.
      await invoke('send_prompt', {
        prompt: '',
        mode: state.mode,
        appMode: state.appMode,
        model: state.modelChoice || null,
        attachments: [],
        agent: state.agentInstructions.trim() || null,
        regenerate: target
      });
    } catch (error) {
      setSending(false); state.reply = null; state.turnStarted = 0;
      notify(error);
      // Rows were already removed, so reload the stored conversation to keep
      // the chat consistent with what a restart would show.
      try { await refreshWorkspace(); } catch {}
    }
  }
  $('messages').addEventListener('contextmenu', async event => {
    const element = event.target instanceof Element ? event.target : null;
    const row = element ? element.closest('.message.user') : null;
    const replyRow = element ? element.closest('.message.assistant:not(.loading)') : null;
    if (!row && !replyRow) return;
    event.preventDefault(); event.stopPropagation();
    if (replyRow) {
      const text = replySource(replyRow);
      const messageId = Number(replyRow.dataset.messageId);
      showMenuAt(event.clientX, event.clientY, [
        menuItem(t('copyReply'), { action: () => copyText(text, 'replyCopied') }),
        menuItem(t('askWithReply'), { action: () => askWithReply(text) }),
        menuItem(t('regenerateReply'), {
          disabled: state.sending,
          title: state.sending ? t('waitRegenerate') : '',
          action: () => regenerateReply(replyRow, messageId)
        })
      ]);
      return;
    }
    const messageId = Number(row.dataset.messageId);
    let index = -1;
    if (Number.isSafeInteger(messageId) && !state.sending) {
      try {
        const entries = await invoke('rewind_list');
        index = (Array.isArray(entries) ? entries : []).findIndex(entry => Number(entry.message_id) === messageId);
      } catch { index = -1; }
    }
    const answerRow = answerAfter(row);
    const answerId = answerRow ? Number(answerRow.dataset.messageId) : NaN;
    showMenuAt(event.clientX, event.clientY, [
      menuItem(t('rewindToBeforeMessage'), {
        disabled: state.sending || index < 0,
        title: state.sending ? t('waitRewind') : (index < 0 ? t('noCheckpointForMessage') : ''),
        action: () => rewindToMessage(messageId)
      }),
      menuItem(t('regenerateReply'), {
        disabled: state.sending || !answerRow,
        title: state.sending ? t('waitRegenerate') : (!answerRow ? t('noAnswerForMessage') : ''),
        action: () => regenerateReply(answerRow, answerId)
      })
    ]);
  });
  // --- Syntax highlighting -------------------------------------------------
  const MAX_HIGHLIGHT = 300000;
  const KEYWORDS = {
    rust: 'as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while',
    js: 'break case catch class const continue debugger default delete do else export extends false finally for function if import in instanceof let new null of return static super switch this throw true try typeof undefined var void while with yield async await interface type enum implements private public protected readonly',
    python: 'and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield',
    shell: 'if then else elif fi for in do done case esac while until function return local export readonly declare source true false',
    go: 'break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil',
    java: 'abstract boolean break byte case catch char class const continue default do double else enum extends final finally float for if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while true false null',
    sql: 'select from where and or not insert into values update set delete create table drop alter add primary key foreign references join left right inner outer on as group by order having limit offset union distinct null is like in exists true false case when then else end',
  };
  const LANGS = {
    rust: { keywords: KEYWORDS.rust, line: ['//'], block: [['/*', '*/']] },
    js: { keywords: KEYWORDS.js, line: ['//'], block: [['/*', '*/']] },
    ts: { keywords: KEYWORDS.js, line: ['//'], block: [['/*', '*/']] },
    // JSX/TSX add tag and attribute names on top of the JS token set.
    jsx: { keywords: KEYWORDS.js, line: ['//'], block: [['/*', '*/']], jsx: true },
    tsx: { keywords: KEYWORDS.js, line: ['//'], block: [['/*', '*/']], jsx: true },
    python: { keywords: KEYWORDS.python, line: ['#'] },
    shell: { keywords: KEYWORDS.shell, line: ['#'], keyChar: '=' },
    go: { keywords: KEYWORDS.go, line: ['//'], block: [['/*', '*/']] },
    java: { keywords: KEYWORDS.java, line: ['//'], block: [['/*', '*/']] },
    sql: { keywords: KEYWORDS.sql, line: ['--'], block: [['/*', '*/']] },
    json: { keywords: 'true false null', keyChar: ':' },
    toml: { keywords: 'true false', line: ['#'], keyChar: '=' },
    yaml: { keywords: 'true false null yes no on off', line: ['#'], keyChar: ':' },
    css: { keywords: '', block: [['/*', '*/']], keyChar: ':' },
    scss: { keywords: '', line: ['//'], block: [['/*', '*/']], keyChar: ':' },
  };
  for (const config of Object.values(LANGS)) config.keywords = new Set(config.keywords.split(/\s+/).filter(Boolean));
  function escapeHtml(text) {
    if (!/[&<>]/.test(text)) return text;
    return text.replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]);
  }
  function span(cls, text) { return `<span class="tok-${cls}">${text}</span>`; }
  function languageFor(path) {
    const name = (path || '').split(/[\\/]/).pop().toLowerCase();
    const ext = name.includes('.') ? name.split('.').pop() : '';
    const map = {
      rs: 'rust', js: 'js', mjs: 'js', cjs: 'js', jsx: 'jsx', ts: 'ts', tsx: 'tsx',
      json: 'json', jsonc: 'json', json5: 'json',
      toml: 'toml', yaml: 'yaml', yml: 'yaml', css: 'css', scss: 'scss', sass: 'scss', less: 'scss', sql: 'sql',
      html: 'html', htm: 'html', xml: 'xml', svg: 'xml', md: 'markdown', markdown: 'markdown',
      vue: 'vue', svelte: 'svelte',
      py: 'python', pyw: 'python', go: 'go', sh: 'shell', bash: 'shell', zsh: 'shell', fish: 'shell',
      c: 'java', h: 'java', cpp: 'java', cc: 'java', hpp: 'java', java: 'java', cs: 'java', kt: 'java',
    };
    if (name === 'dockerfile' || name === 'makefile' || name === '.gitignore' || name === '.editorconfig') return 'shell';
    return map[ext] || null;
  }
  const LANG_LABELS = { rust: 'RUST', js: 'JAVASCRIPT', ts: 'TYPESCRIPT', jsx: 'JSX', tsx: 'TSX', json: 'JSON', toml: 'TOML', yaml: 'YAML', css: 'CSS', scss: 'SCSS', sql: 'SQL', python: 'PYTHON', go: 'GO', shell: 'SHELL', java: 'JAVA', html: 'HTML', xml: 'XML', markdown: 'MARKDOWN', vue: 'VUE', svelte: 'SVELTE' };
  function displayLanguage(path) {
    const lang = languageFor(path);
    return lang ? (LANG_LABELS[lang] || lang.toUpperCase()) : t('plainText');
  }
  // --- Code formatting -----------------------------------------------------
  // JSX/TSX stay out: the brace indenter has no notion of tag nesting and
  // would flatten multi-line JSX, so those files report "unsupported" instead.
  const FORMAT_LANGS = new Set(['rust', 'js', 'ts', 'json', 'css', 'scss', 'go', 'java']);
  function rustCharLiteralLength(code, i) {
    let j = i + 1;
    if (code[j] === '\\') {
      j++;
      if (code[j] === 'u' && code[j + 1] === '{') {
        const close = code.indexOf('}', j + 2);
        if (close < 0) return 0;
        j = close + 1;
      } else if (code[j] === 'x') j += 3;
      else j++;
    } else if (code[j] !== undefined && code[j] !== '\n' && code[j] !== "'") j++;
    else return 0;
    return code[j] === "'" ? j + 1 - i : 0;
  }
  function scanBraceLines(code, lang) {
    const lines = code.split('\n');
    const jsish = lang === 'js' || lang === 'ts' || lang === 'jsx' || lang === 'tsx';
    const protectedLines = new Array(lines.length).fill(false);
    const lineLevels = new Array(lines.length).fill(null);
    const hadContent = new Array(lines.length).fill(false);
    const lineComments = lang !== 'json' && lang !== 'css';
    const stack = [];
    const firstBraceSeq = new Array(lines.length).fill(-1);
    let delimiterSeq = 0;
    const levelOf = () => {
      let level = 0;
      for (let index = 0; index < stack.length; index++) {
        const entry = stack[index];
        if (entry.char === '{') { level++; continue; }
        // A paren or bracket opened before the first brace on its line does not
        // add indentation, even after that brace has been closed (e.g. `}, 60);`).
        if (firstBraceSeq[entry.line] >= 0 && entry.seq < firstBraceSeq[entry.line]) continue;
        level++;
      }
      return level;
    };
    const popDelimiter = c => {
      const want = c === '}' ? '{' : c === ')' ? '(' : '[';
      for (let index = stack.length - 1; index >= 0; index--) {
        if (stack[index].char === want) { stack.splice(index, 1); return; }
      }
    };
    let mode = 'code', quote = '', rawClose = '', line = 0, leadingPhase = true, regexClass = false;
    const isId = c => /[A-Za-z0-9_$]/.test(c);
    const regexKeywords = new Set(['return', 'typeof', 'instanceof', 'in', 'of', 'new', 'delete', 'void', 'case', 'do', 'else', 'yield', 'await', 'throw']);
    const regexAllowedAt = index => {
      let j = index - 1;
      while (j >= 0 && (code[j] === ' ' || code[j] === '\t')) j--;
      if (j < 0 || code[j] === '\n') return true;
      const prev = code[j];
      if ('(,=:[!&|?{};+-*%^~<>'.includes(prev)) return true;
      if (isId(prev)) {
        let k = j;
        while (k >= 0 && isId(code[k])) k--;
        return regexKeywords.has(code.slice(k + 1, j + 1));
      }
      return false;
    };
    const markContent = () => {
      hadContent[line] = true;
      if (leadingPhase) { lineLevels[line] = levelOf(); leadingPhase = false; }
    };
    for (let i = 0; i < code.length; i++) {
      const c = code[i];
      if (c === '\n') {
        if (lineLevels[line] === null && hadContent[line]) lineLevels[line] = levelOf();
        line++;
        leadingPhase = true;
        if (mode === 'regex') mode = 'code';
        if (line < lines.length) protectedLines[line] = mode === 'block' || mode === 'string' || mode === 'raw';
        continue;
      }
      if (mode === 'block') {
        if (code.startsWith('*/', i)) { mode = 'code'; i++; }
        continue;
      }
      if (mode === 'raw') {
        if (code.startsWith(rawClose, i)) { mode = 'code'; i += rawClose.length - 1; }
        continue;
      }
      if (mode === 'string') {
        if (c === '\\') { i++; continue; }
        if (c === quote) mode = 'code';
        continue;
      }
      if (mode === 'regex') {
        if (c === '\\') { i++; continue; }
        if (c === '[') regexClass = true;
        else if (c === ']') regexClass = false;
        else if (c === '/' && !regexClass) mode = 'code';
        continue;
      }
      if (c === ' ' || c === '\t' || c === '\r') continue;
      if (leadingPhase && (c === '}' || c === ')' || c === ']')) {
        hadContent[line] = true;
        popDelimiter(c);
        continue;
      }
      markContent();
      if (lineComments && c === '/' && code[i + 1] === '/') {
        const end = code.indexOf('\n', i);
        if (end < 0) break;
        i = end - 1;
        continue;
      }
      if (lang !== 'json' && c === '/' && code[i + 1] === '*') { mode = 'block'; i++; continue; }
      if (jsish && c === '/' && regexAllowedAt(i)) { mode = 'regex'; regexClass = false; continue; }
      if (c === '"' || (c === "'" && lang !== 'rust')) { mode = 'string'; quote = c; continue; }
      if (c === '`' && jsish) { mode = 'string'; quote = c; continue; }
      if (c === "'" && lang === 'rust') {
        const length = rustCharLiteralLength(code, i);
        if (length) i += length - 1;
        continue;
      }
      if (lang === 'rust' && (c === 'r' || c === 'b') && (i === 0 || !isId(code[i - 1]))) {
        const match = /^(?:b?r)(#*)"/.exec(code.slice(i, i + 32));
        if (match) { mode = 'raw'; rawClose = '"' + match[1]; i += match[0].length - 1; continue; }
      }
      if (c === '{' || c === '(' || c === '[') {
        stack.push({ char: c, line, seq: ++delimiterSeq });
        if (c === '{' && firstBraceSeq[line] < 0) firstBraceSeq[line] = delimiterSeq;
      } else if (c === '}' || c === ')' || c === ']') popDelimiter(c);
    }
    if (line < lines.length && lineLevels[line] === null && hadContent[line]) lineLevels[line] = levelOf();
    return { lines, protectedLines, lineLevels };
  }
  function indentUnitFor(lang) {
    if (lang === 'go') return '\t';
    return ['js', 'ts', 'jsx', 'tsx', 'json', 'css', 'scss'].includes(lang) ? '  ' : '    ';
  }
  function formatText(text, path) {
    const lang = languageFor(path);
    if (!FORMAT_LANGS.has(lang)) return null;
    const scan = scanBraceLines(text, lang);
    const unit = indentUnitFor(lang);
    const out = [];
    for (let i = 0; i < scan.lines.length; i++) {
      const raw = scan.lines[i];
      if (scan.protectedLines[i]) { out.push(raw); continue; }
      const content = raw.replace(/^[ \t]+/, '').replace(/[ \t]+$/, '');
      if (!content) { out.push(''); continue; }
      out.push(unit.repeat(Math.max(0, scan.lineLevels[i] ?? 0)) + content);
    }
    return out.join('\n');
  }
  // Char-code predicates: the old per-character regex tests (`/[A-Za-z_$]/`,
  // `/[0-9]/`) dominated the highlight time on large files.
  const isIdStartCode = d => (d >= 65 && d <= 90) || (d >= 97 && d <= 122) || d === 95 || d === 36;
  const isIdCode = d => isIdStartCode(d) || (d >= 48 && d <= 57);
  function highlightGeneric(code, config) {
    let out = '', i = 0;
    const n = code.length;
    const lineComments = config.line || [];
    const blocks = config.block || [];
    const lineMask = new Uint8Array(128);
    for (const prefix of lineComments) {
      const head = prefix.charCodeAt(0);
      if (head < 128) lineMask[head] = 1;
    }
    const blockMask = new Uint8Array(128);
    for (const block of blocks) {
      const head = block[0].charCodeAt(0);
      if (head < 128) blockMask[head] = 1;
    }
    const jsx = config.jsx === true;
    let inTag = false, tagDepth = 0;
    // A '<' only starts JSX where an expression can begin (after `(`, `=`,
    // `return`, another tag's `>`, ...); comparisons like `a < b` must stay
    // plain punctuation.
    const jsxTagStart = index => {
      const next = code.charCodeAt(index + 1);
      if (!(next === 62 || next === 47 || isIdStartCode(next))) return false;
      let p = index - 1;
      while (p >= 0 && (code[p] === ' ' || code[p] === '\t' || code[p] === '\n' || code[p] === '\r')) p--;
      if (p < 0) return true;
      if ('([{=,>?:;&|'.includes(code[p])) return true;
      if (!isIdCode(code.charCodeAt(p))) return false;
      let q = p;
      while (q >= 0 && isIdCode(code.charCodeAt(q))) q--;
      const word = code.slice(q + 1, p + 1);
      return word === 'return' || word === 'yield' || word === 'await' || word === 'case' || word === 'default';
    };
    while (i < n) {
      const c = code[i];
      const d = code.charCodeAt(i);
      if (d < 128 && lineMask[d]) {
        const lineComment = lineComments.find(prefix => code.startsWith(prefix, i));
        if (lineComment) {
          let end = code.indexOf('\n', i);
          if (end < 0) end = n;
          out += span('com', escapeHtml(code.slice(i, end)));
          i = end;
          continue;
        }
      }
      if (d < 128 && blockMask[d]) {
        const block = blocks.find(([open]) => code.startsWith(open, i));
        if (block) {
          let end = code.indexOf(block[1], i + block[0].length);
          end = end < 0 ? n : end + block[1].length;
          out += span('com', escapeHtml(code.slice(i, end)));
          i = end;
          continue;
        }
      }
      if (c === '"' || c === "'" || c === '`') {
        let j = i + 1;
        while (j < n) {
          if (code[j] === '\\') { j += 2; continue; }
          if (code[j] === c) { j++; break; }
          if (code[j] === '\n' && c !== '`') break;
          j++;
        }
        let k = j;
        while (k < n && (code.charCodeAt(k) === 32 || code.charCodeAt(k) === 9)) k++;
        const isKey = config.keyChar && code[k] === config.keyChar;
        out += span(isKey ? 'key' : 'str', escapeHtml(code.slice(i, j)));
        i = j;
        continue;
      }
      if (jsx && !inTag && c === '<' && jsxTagStart(i)) {
        out += '&lt;';
        inTag = true;
        tagDepth = 0;
        i++;
        continue;
      }
      if (inTag) {
        if (c === '{') { tagDepth++; out += '{'; i++; continue; }
        if (c === '}' && tagDepth > 0) { tagDepth--; out += '}'; i++; continue; }
        if (c === '>' && tagDepth === 0) { out += '&gt;'; inTag = false; i++; continue; }
      }
      if (d >= 48 && d <= 57) {
        let j = i;
        while (j < n) {
          const value = code.charCodeAt(j);
          if (!((value >= 48 && value <= 57) || (value >= 97 && value <= 102) || (value >= 65 && value <= 70) ||
                value === 120 || value === 88 || value === 46 || value === 95)) break;
          j++;
        }
        out += span('num', code.slice(i, j));
        i = j;
        continue;
      }
      if (isIdStartCode(d)) {
        let j = i;
        while (j < n && isIdCode(code.charCodeAt(j))) j++;
        const word = code.slice(i, j);
        let k = j;
        while (k < n && (code.charCodeAt(k) === 32 || code.charCodeAt(k) === 9)) k++;
        let cls = '';
        if (inTag && tagDepth === 0) {
          let p = i - 1;
          while (p >= 0 && (code[p] === ' ' || code[p] === '\t')) p--;
          const opens = p >= 0 && code[p] === '<';
          const closes = p >= 1 && code[p] === '/' && code[p - 1] === '<';
          if (opens || closes) cls = 'kw';
          else if (code[k] === '=') cls = 'key';
          else if (d >= 65 && d <= 90) cls = 'type';
        } else {
          if (config.keywords.has(word)) cls = 'kw';
          else if (config.keyChar && code[k] === config.keyChar) cls = 'key';
          else if (code[j] === '(') cls = 'fn';
          else if (d >= 65 && d <= 90) cls = 'type';
        }
        out += cls ? span(cls, word) : escapeHtml(word);
        i = j;
        continue;
      }
      if (c === '&') out += '&amp;';
      else if (c === '<') out += '&lt;';
      else if (c === '>') out += '&gt;';
      else out += c;
      i++;
    }
    return out;
  }
  function highlightMarkup(code) {
    const parts = [];
    const hold = (cls, text) => { parts.push(span(cls, text)); return `\u0000${parts.length - 1}\u0000`; };
    let text = escapeHtml(code);
    text = text.replace(/<!--[\s\S]*?-->/g, m => hold('com', m));
    // `{{ expression }}` is the Vue template interpolation; colouring it here
    // keeps markup highlighting usable for .vue templates.
    text = text.replace(/\{\{[\s\S]*?\}\}/g, m => hold('num', m));
    text = text.replace(/(&lt;\/?)([A-Za-z][\w:-]*)/g, (m, open, tag) => open + hold('kw', tag));
    text = text.replace(/("[^"\n]*"|'[^'\n]*')/g, m => hold('str', m));
    text = text.replace(/([\w:-]+)=/g, (m, name) => hold('key', name) + '=');
    return text.replace(/\u0000(\d+)\u0000/g, (m, index) => parts[Number(index)]);
  }
  // Vue/Svelte single-file components mix template markup with script and
  // style blocks, so each top-level block is painted with the language it
  // actually contains instead of treating the whole file as markup.
  function sfcTagEnd(code, start) {
    let quote = '';
    for (let i = start; i < code.length; i++) {
      const c = code[i];
      if (quote) { if (c === quote) quote = ''; continue; }
      if (c === '"' || c === "'") quote = c;
      else if (c === '>') return i + 1;
    }
    return code.length;
  }
  function highlightSfc(code) {
    const token = /<!--|<(template|script|style)(?=[\s>/])/gi;
    let out = '', i = 0;
    const n = code.length;
    while (i < n) {
      token.lastIndex = i;
      const found = token.exec(code);
      if (!found) { out += highlightMarkup(code.slice(i)); break; }
      out += highlightMarkup(code.slice(i, found.index));
      if (found[0] === '<!--') {
        const end = code.indexOf('-->', found.index + 4);
        const stop = end < 0 ? n : end + 3;
        out += highlightMarkup(code.slice(found.index, stop));
        i = stop;
        continue;
      }
      const tag = found[1].toLowerCase();
      const openEnd = sfcTagEnd(code, found.index);
      out += highlightMarkup(code.slice(found.index, openEnd));
      if (code[openEnd - 2] === '/') { i = openEnd; continue; }
      let innerEnd = n, closeEnd = n;
      if (tag === 'template') {
        // Vue allows nested <template v-if> blocks, so the outer block only
        // ends when its own depth returns to zero.
        let depth = 1;
        const scan = /<(\/?)template(?=[\s>])/gi;
        scan.lastIndex = openEnd;
        let match;
        while ((match = scan.exec(code))) {
          if (match[1]) {
            if (--depth === 0) { innerEnd = match.index; closeEnd = sfcTagEnd(code, match.index); break; }
          } else depth++;
        }
      } else {
        const close = new RegExp('</' + tag + '(?=[\\s>])', 'i');
        const match = close.exec(code.slice(openEnd));
        if (match) { innerEnd = openEnd + match.index; closeEnd = sfcTagEnd(code, innerEnd); }
      }
      const inner = code.slice(openEnd, innerEnd);
      if (tag === 'script') out += highlightGeneric(inner, LANGS.jsx);
      else if (tag === 'style') out += highlightGeneric(inner, LANGS.scss);
      else out += highlightMarkup(inner);
      if (closeEnd > innerEnd) out += highlightMarkup(code.slice(innerEnd, closeEnd));
      i = closeEnd;
    }
    return out;
  }
  function highlightMarkdown(code) {
    const parts = [];
    const hold = (cls, text) => { parts.push(span(cls, text)); return `\u0000${parts.length - 1}\u0000`; };
    let text = escapeHtml(code);
    text = text.replace(/```[\s\S]*?```/g, m => hold('str', m));
    text = text.replace(/^(#{1,6} [^\n]*)$/gm, (m, heading) => hold('kw', heading));
    text = text.replace(/`[^`\n]+`/g, m => hold('str', m));
    text = text.replace(/\[([^\]\n]*)\]\(([^)\n]*)\)/g, (m, label, url) => `[${hold('fn', label)}](${hold('str', url)})`);
    text = text.replace(/\*\*[^*\n]+\*\*/g, m => hold('type', m));
    text = text.replace(/^(\s*)([-*+] |\d+\. )/gm, (m, indent, marker) => indent + hold('num', marker));
    return text.replace(/\u0000(\d+)\u0000/g, (m, index) => parts[Number(index)]);
  }
  function renderHighlight() {
    const highlight = $('highlight');
    const code = $('editor').value;
    const lang = languageFor(state.path);
    // Files without token markup (and oversized buffers) are painted by the
    // textarea itself. Mirroring the whole buffer into the highlight layer
    // would make Chromium lay the same text out twice, which costs ~100ms
    // per 200KB file while adding no colours.
    const plain = code.length > MAX_HIGHLIGHT
      || !(lang === 'html' || lang === 'xml' || lang === 'markdown' || lang === 'vue' || lang === 'svelte' || LANGS[lang]);
    if (plain) {
      if (highlight.textContent) highlight.textContent = '';
      $('editor-wrap').classList.add('plain-text');
      return;
    }
    $('editor-wrap').classList.remove('plain-text');
    if (lang === 'html' || lang === 'xml') { highlight.innerHTML = highlightMarkup(code); }
    else if (lang === 'markdown') { highlight.innerHTML = highlightMarkdown(code); }
    else if (lang === 'vue' || lang === 'svelte') { highlight.innerHTML = highlightSfc(code); }
    else { highlight.innerHTML = highlightGeneric(code, LANGS[lang]); }
    syncHighlightScroll();
  }
  // Textareas reserve layout space for their scrollbars, so their scrollable
  // range is larger than the highlight layer's. Near the end of a file with
  // long lines the mirror would clamp a few pixels short and the painted text
  // would drift behind the caret. Match the textarea's scrollbar gutters so
  // both layers can reach the same scroll offsets.
  const highlightGutter = { x: -1, y: -1 };
  function syncHighlightScroll() {
    const editor = $('editor'), highlight = $('highlight');
    const gutterX = editor.offsetWidth - editor.clientWidth;
    const gutterY = editor.offsetHeight - editor.clientHeight;
    if (gutterX !== highlightGutter.x || gutterY !== highlightGutter.y) {
      const style = getComputedStyle(editor);
      highlight.style.paddingRight = `${(parseFloat(style.paddingRight) || 0) + gutterX}px`;
      highlight.style.paddingBottom = `${(parseFloat(style.paddingBottom) || 0) + gutterY}px`;
      highlightGutter.x = gutterX; highlightGutter.y = gutterY;
    }
    highlight.scrollTop = editor.scrollTop;
    highlight.scrollLeft = editor.scrollLeft;
  }
  if (typeof ResizeObserver === 'function') {
    // The textarea's scrollbar gutters change when the editor, terminal or AI
    // panel is resized; keep the mirror's compensation in step.
    new ResizeObserver(() => syncHighlightScroll()).observe($('editor'));
  }
  const editorLineCache = { text: null, starts: null };
  /// Cached newline offsets for the current buffer. Rebuilt only when the
  /// text changes, so caret and gutter updates stay proportional to the
  /// visible lines instead of scanning the whole file on every scroll.
  function editorLineStarts() {
    const text = $('editor').value;
    if (editorLineCache.starts && editorLineCache.text === text) return editorLineCache.starts;
    const starts = [0];
    let index = text.indexOf('\n');
    while (index !== -1) {
      starts.push(index + 1);
      index = text.indexOf('\n', index + 1);
    }
    editorLineCache.text = text;
    editorLineCache.starts = starts;
    return starts;
  }
  function editorLineIndex(starts, offset) {
    let low = 0, high = starts.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (starts[mid] <= offset) low = mid;
      else high = mid - 1;
    }
    return low;
  }
  /// Chromium positions line boxes in 1/64 px LayoutUnits. Multiplying the
  /// fractional CSS line-height by the line index drifts a few pixels deep
  /// into a file, so quantize the same way before doing that math.
  function layoutLineHeight(style) {
    return Math.round((parseFloat(style.lineHeight) || 22) * 64) / 64;
  }
  function updateGutter() {
    const gutter = $('gutter'), editor = $('editor');
    if (state.path === null || $('editor-wrap').hidden) {
      if (!gutter.hidden) { gutter.hidden = true; gutter.replaceChildren(); }
      return;
    }
    gutter.hidden = false;
    const style = getComputedStyle(editor);
    const lineHeight = layoutLineHeight(style);
    const paddingTop = parseFloat(style.paddingTop) || 24;
    const scrollTop = editor.scrollTop;
    const starts = editorLineStarts();
    const total = starts.length;
    const caretLine = editorLineIndex(starts, viCaretPos());
    const first = Math.max(0, Math.floor((scrollTop - paddingTop) / lineHeight));
    const last = Math.min(total - 1, first + Math.ceil(editor.clientHeight / lineHeight) + 1);
    const fragment = document.createDocumentFragment();
    for (let line = first; line <= last; line++) {
      const span = document.createElement('span');
      span.className = 'gutter-line' + (line === caretLine ? ' current' : '');
      span.textContent = line === caretLine ? '0' : String(Math.abs(line - caretLine));
      span.style.top = `${paddingTop + line * lineHeight - scrollTop}px`;
      span.style.lineHeight = `${lineHeight}px`;
      fragment.append(span);
    }
    gutter.replaceChildren(fragment);
  }
  const complete = { items: [], index: 0, start: 0, active: false };
  const mirror = document.createElement('pre');
  mirror.className = 'editor-mirror'; mirror.setAttribute('aria-hidden', 'true');
  $('editor-wrap').append(mirror);
  /// Caret position without laying out the whole buffer: the line index comes
  /// from the cached newline offsets and only the current line's prefix is
  /// measured. The old version re-laid out every character before the caret
  /// on each scroll and keystroke.
  function caretPoint(pos = $('editor').selectionStart) {
    const editor = $('editor'), style = getComputedStyle(editor);
    const starts = editorLineStarts();
    pos = Math.max(0, Math.min(pos, editor.value.length));
    const line = editorLineIndex(starts, pos);
    const lineHeight = layoutLineHeight(style);
    const prefix = editor.value.slice(starts[line], pos);
    let width = 0;
    if (prefix) {
      mirror.style.font = style.font;
      mirror.style.letterSpacing = style.letterSpacing;
      mirror.style.tabSize = style.tabSize;
      mirror.style.whiteSpace = 'pre';
      mirror.style.padding = '0';
      const measure = document.createElement('span');
      measure.textContent = prefix;
      mirror.replaceChildren(measure);
      width = measure.getBoundingClientRect().width;
      mirror.textContent = '';
    }
    return {
      x: (parseFloat(style.paddingLeft) || 0) + width - editor.scrollLeft,
      y: (parseFloat(style.paddingTop) || 0) + line * lineHeight - editor.scrollTop,
    };
  }
  function suggest(prefix) {
    const lower = prefix.toLowerCase();
    const scores = new Map();
    const config = LANGS[languageFor(state.path)];
    if (config) config.keywords.forEach(word => scores.set(word, 1000));
    const pattern = /[A-Za-z_$][A-Za-z0-9_$]{2,}/g;
    const text = $('editor').value;
    let match;
    while ((match = pattern.exec(text))) scores.set(match[0], (scores.get(match[0]) || 0) + 1);
    const result = [];
    for (const [word, score] of scores) if (word !== prefix && word.toLowerCase().startsWith(lower)) result.push([word, score]);
    result.sort((a, b) => b[1] - a[1] || a[0].length - b[0].length || a[0].localeCompare(b[0]));
    return result.slice(0, 8).map(entry => entry[0]);
  }
  function hideComplete() {
    complete.active = false; complete.items = []; complete.index = 0;
    $('complete').hidden = true;
  }
  function positionComplete() {
    if (!complete.active) return;
    const editor = $('editor'), box = $('complete'), wrap = $('editor-wrap');
    const point = caretPoint();
    const lineHeight = layoutLineHeight(getComputedStyle(editor));
    const width = box.offsetWidth || 200, height = box.offsetHeight || 0;
    const left = Math.min(Math.max(point.x, 4), Math.max(4, wrap.clientWidth - width - 4));
    let top = point.y + lineHeight + 2;
    if (top + height > wrap.clientHeight - 4) top = Math.max(4, point.y - height - 2);
    box.style.left = `${left}px`; box.style.top = `${top}px`;
  }
  function renderComplete() {
    const box = $('complete');
    const typed = $('editor').selectionStart - complete.start;
    box.replaceChildren(...complete.items.map((word, index) => {
      const row = document.createElement('button');
      row.type = 'button'; row.className = 'complete-item' + (index === complete.index ? ' selected' : '');
      row.setAttribute('role', 'option'); row.setAttribute('aria-selected', String(index === complete.index));
      const strong = document.createElement('strong'); strong.textContent = word.slice(0, typed);
      row.append(strong, document.createTextNode(word.slice(typed)));
      row.addEventListener('mousedown', event => { event.preventDefault(); complete.index = index; acceptComplete(); });
      return row;
    }));
    box.hidden = false;
    positionComplete();
  }
  function moveComplete(step) {
    complete.index = (complete.index + step + complete.items.length) % complete.items.length;
    renderComplete();
  }
  function acceptComplete() {
    if (!complete.active) return;
    const editor = $('editor'), word = complete.items[complete.index];
    editor.setRangeText(word, complete.start, editor.selectionStart, 'end');
    historyRecord('acceptComplete');
    hideComplete(); refreshEditorStatus(); renderHighlight();
  }
  function showComplete() {
    const editor = $('editor');
    if (editor.selectionStart !== editor.selectionEnd || editor.value.length > MAX_HIGHLIGHT) return hideComplete();
    const text = editor.value;
    let start = editor.selectionStart;
    while (start > 0 && /[A-Za-z0-9_$]/.test(text[start - 1])) start--;
    const prefix = text.slice(start, editor.selectionStart);
    if (prefix.length < 2 || !/^[A-Za-z_$]/.test(prefix)) return hideComplete();
    const items = suggest(prefix);
    if (!items.length) return hideComplete();
    complete.items = items; complete.index = 0; complete.start = start; complete.active = true;
    renderComplete();
  }
  // --- Vim modal editing ---------------------------------------------------
  const vi = { mode: 'normal', count: '', op: null, opCount: 1, waiting: null, anchor: 0, visualLine: false, executing: false, register: { text: '', linewise: false } };
  const blockCaret = document.createElement('div');
  blockCaret.className = 'vi-caret'; blockCaret.hidden = true;
  $('editor-wrap').append(blockCaret);
  let viCharWidth = 0;
  function viCaretPos() {
    const editor = $('editor');
    if (vi.mode === 'visual' && editor.selectionDirection === 'backward') return editor.selectionStart;
    return editor.selectionEnd;
  }
  function measureCharWidth() {
    const style = getComputedStyle($('editor'));
    mirror.style.font = style.font; mirror.style.letterSpacing = style.letterSpacing;
    mirror.style.padding = style.padding; mirror.style.tabSize = style.tabSize;
    const marker = document.createElement('span'); marker.textContent = '\u200b';
    const filler = document.createTextNode('');
    mirror.replaceChildren(filler, marker);
    const base = marker.offsetLeft;
    filler.textContent = 'M';
    const width = marker.offsetLeft - base;
    mirror.textContent = '';
    return width || 8;
  }
  function refreshModeBadge() {
    const badge = $('vi-mode');
    badge.hidden = state.path === null;
    badge.textContent = vi.mode === 'insert' ? 'INSERT'
      : vi.mode === 'command' ? 'COMMAND'
        : vi.mode === 'visual' ? (vi.visualLine ? 'VISUAL LINE' : 'VISUAL')
          : 'NORMAL';
    badge.className = 'vi-mode vi-' + vi.mode;
  }
  function viSetMode(mode) {
    if (mode !== 'visual') vi.visualLine = false;
    vi.mode = mode; vi.count = ''; vi.op = null; vi.opCount = 1; vi.waiting = null;
    refreshModeBadge();
    $('editor').classList.toggle('mode-insert', mode === 'insert');
    updateBlockCaret();
  }
  function viResetEditor() {
    hideComplete();
    $('vi-command-bar').hidden = true;
    viSetMode('normal');
  }
  function updateBlockCaret() {
    const editor = $('editor');
    if (!editor || state.path === null || vi.mode === 'insert' || vi.mode === 'command' || document.activeElement !== editor) { blockCaret.hidden = true; return; }
    if (!viCharWidth) viCharWidth = measureCharWidth();
    const point = caretPoint(viCaretPos());
    const lineHeight = layoutLineHeight(getComputedStyle(editor));
    blockCaret.style.left = `${point.x}px`; blockCaret.style.top = `${point.y}px`;
    blockCaret.style.width = `${viCharWidth}px`; blockCaret.style.height = `${lineHeight}px`;
    blockCaret.hidden = false;
  }
  function setCaret(pos) {
    const editor = $('editor'), text = editor.value;
    pos = Math.max(0, Math.min(pos, text.length));
    editor.setSelectionRange(pos, pos);
    scrollCaretIntoView();
    updateBlockCaret();
  }
  function scrollCaretIntoView() {
    const editor = $('editor'), style = getComputedStyle(editor);
    const point = caretPoint(viCaretPos());
    const lineHeight = layoutLineHeight(style);
    const padTop = parseFloat(style.paddingTop) || 0, padBottom = parseFloat(style.paddingBottom) || 0;
    const padLeft = parseFloat(style.paddingLeft) || 0, padRight = parseFloat(style.paddingRight) || 0;
    const width = viCharWidth || 8;
    if (point.y < padTop) editor.scrollTop = Math.max(0, editor.scrollTop + point.y - padTop);
    else if (point.y + lineHeight > editor.clientHeight - padBottom) editor.scrollTop += point.y + lineHeight - (editor.clientHeight - padBottom);
    if (point.x < padLeft) editor.scrollLeft = Math.max(0, editor.scrollLeft + point.x - padLeft);
    else if (point.x + width > editor.clientWidth - padRight) editor.scrollLeft += point.x + width - (editor.clientWidth - padRight);
  }
  function viEdit(start, end, insert) {
    const editor = $('editor');
    vi.executing = true;
    editor.focus();
    editor.setSelectionRange(start, end);
    if (insert) document.execCommand('insertText', false, insert);
    else document.execCommand('delete');
    vi.executing = false;
  }
  function startInsert(pos) {
    const editor = $('editor'), text = editor.value;
    pos = Math.max(0, Math.min(pos, text.length));
    viSetMode('insert');
    editor.focus();
    editor.setSelectionRange(pos, pos);
    scrollCaretIntoView();
    updateBlockCaret();
  }
  function finishInsert() {
    hideComplete();
    const editor = $('editor'), text = editor.value;
    let pos = editor.selectionStart;
    if (pos > 0 && text[pos - 1] !== '\n') pos -= 1;
    viSetMode('normal');
    setCaret(pos);
  }
  function viResetPending() {
    vi.op = null; vi.opCount = 1; vi.count = ''; vi.waiting = null;
    updateBlockCaret();
  }
  function lineStartAt(text, pos) { return text.lastIndexOf('\n', pos - 1) + 1; }
  function lineEndAt(text, pos) { const i = text.indexOf('\n', pos); return i < 0 ? text.length : i; }
  function firstNonBlank(text, start, end) {
    let i = start;
    while (i < end && (text[i] === ' ' || text[i] === '\t')) i++;
    return i;
  }
  function charClass(ch, big) {
    if (!ch) return 0;
    if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r') return 0;
    if (big) return 1;
    return /[A-Za-z0-9_$]/.test(ch) || ch.charCodeAt(0) > 127 ? 1 : 2;
  }
  function moveVertical(text, pos, delta, count) {
    const start = lineStartAt(text, pos), column = pos - start;
    let target = start;
    for (let i = 0; i < count; i++) {
      if (delta > 0) {
        const end = lineEndAt(text, target);
        if (end >= text.length) return text.length;
        target = end + 1;
      } else {
        if (target === 0) return 0;
        target = lineStartAt(text, target - 1);
      }
    }
    const end = lineEndAt(text, target);
    return target + Math.min(column, end - target);
  }
  function moveWordForward(text, pos, count, big) {
    const n = text.length;
    for (let c = 0; c < count; c++) {
      if (pos >= n) break;
      const cls = charClass(text[pos], big);
      if (cls !== 0) while (pos < n && charClass(text[pos], big) === cls) pos++;
      while (pos < n && charClass(text[pos], big) === 0) pos++;
    }
    return Math.min(pos, n);
  }
  function moveWordBackward(text, pos, count, big) {
    for (let c = 0; c < count; c++) {
      if (pos <= 0) break;
      pos--;
      while (pos > 0 && charClass(text[pos], big) === 0) pos--;
      const cls = charClass(text[pos], big);
      while (pos > 0 && charClass(text[pos - 1], big) === cls) pos--;
    }
    return pos;
  }
  function moveWordEnd(text, pos, count, big) {
    const n = text.length;
    for (let c = 0; c < count; c++) {
      if (pos < n - 1) pos++;
      while (pos < n && charClass(text[pos], big) === 0) pos++;
      if (pos >= n) { pos = n; break; }
      const cls = charClass(text[pos], big);
      while (pos + 1 < n && charClass(text[pos + 1], big) === cls) pos++;
    }
    return Math.min(pos, n);
  }
  function findChar(text, pos, char, dir, stopBefore, count) {
    const start = lineStartAt(text, pos), end = lineEndAt(text, pos);
    let p = pos;
    for (let c = 0; c < count; c++) {
      if (dir > 0) {
        p = text.indexOf(char, p + 1);
        if (p < 0 || p > end) return -1;
      } else {
        p = text.lastIndexOf(char, p - 1);
        if (p < 0 || p < start) return -1;
      }
    }
    return stopBefore ? p - dir : p;
  }
  function lineStartForLine(text, line) {
    let pos = 0;
    for (let i = 1; i < line; i++) {
      const next = text.indexOf('\n', pos);
      if (next < 0) return lineStartAt(text, text.length);
      pos = next + 1;
    }
    return pos;
  }
  function goLine(text, count) {
    if (count > 1) {
      const start = lineStartForLine(text, count);
      return firstNonBlank(text, start, lineEndAt(text, start));
    }
    const start = lineStartAt(text, text.length);
    return firstNonBlank(text, start, lineEndAt(text, text.length));
  }
  function linewiseRange(text, pos, count, up) {
    let start = lineStartAt(text, pos);
    if (!up) {
      let end = start;
      for (let i = 0; i < count; i++) {
        const e = lineEndAt(text, end);
        end = e < text.length ? e + 1 : e;
        if (e >= text.length) break;
      }
      return { start, end, linewise: true };
    }
    let end = lineEndAt(text, start);
    if (end < text.length) end += 1;
    for (let i = 0; i < count - 1; i++) {
      if (start === 0) break;
      start = lineStartAt(text, start - 1);
    }
    return { start, end, linewise: true };
  }
  function motionPosition(key, count, char) {
    const text = $('editor').value, pos = viCaretPos();
    switch (key) {
      case 'h': case 'ArrowLeft': case 'Backspace': return Math.max(0, pos - count);
      case 'l': case 'ArrowRight': case ' ': return Math.min(text.length, pos + count);
      case 'j': case 'ArrowDown': case 'Enter': return moveVertical(text, pos, 1, count);
      case 'k': case 'ArrowUp': return moveVertical(text, pos, -1, count);
      case '0': case 'Home': return lineStartAt(text, pos);
      case '^': return firstNonBlank(text, lineStartAt(text, pos), lineEndAt(text, pos));
      case '$': case 'End': { const start = lineStartAt(text, pos), end = lineEndAt(text, pos); return end > start ? end - 1 : end; }
      case 'w': case 'W': return moveWordForward(text, pos, count, key === 'W');
      case 'b': case 'B': return moveWordBackward(text, pos, count, key === 'B');
      case 'e': case 'E': return moveWordEnd(text, pos, count, key === 'E');
      case 'G': return goLine(text, count);
      case 'gg': return count > 1 ? firstNonBlank(text, lineStartForLine(text, count), lineEndAt(text, lineStartForLine(text, count))) : 0;
      case 'f': case 'F': case 't': case 'T': {
        const dir = key === 'f' || key === 't' ? 1 : -1;
        const stop = key === 't' || key === 'T';
        const p = findChar(text, pos, char, dir, stop, count);
        return p < 0 ? pos : p;
      }
      default: return null;
    }
  }
  function rangeForMotion(key, count, char) {
    const text = $('editor').value, pos = viCaretPos();
    const lineStart = lineStartAt(text, pos), lineEnd = lineEndAt(text, pos);
    switch (key) {
      case 'h': case 'ArrowLeft': case 'Backspace': return { start: Math.max(0, pos - count), end: pos };
      case 'l': case 'ArrowRight': case ' ': return { start: pos, end: Math.min(text.length, pos + count) };
      case 'j': case 'ArrowDown': case 'Enter': return linewiseRange(text, pos, count + 1, false);
      case 'k': case 'ArrowUp': return linewiseRange(text, pos, count + 1, true);
      case '0': case 'Home': return { start: lineStart, end: pos };
      case '^': return { start: firstNonBlank(text, lineStart, lineEnd), end: pos };
      case '$': case 'End': return { start: pos, end: lineEnd };
      case 'w': case 'W': return { start: pos, end: moveWordForward(text, pos, count, key === 'W') };
      case 'b': case 'B': return { start: moveWordBackward(text, pos, count, key === 'B'), end: pos };
      case 'e': case 'E': {
        const target = moveWordEnd(text, pos, count, key === 'E');
        return target >= pos ? { start: pos, end: Math.min(text.length, target + 1) } : { start: target, end: pos };
      }
      case 'G': return { start: lineStart, end: text.length, linewise: true };
      case 'gg': return { start: 0, end: lineEnd < text.length ? lineEnd + 1 : lineEnd, linewise: true };
      case 'f': { const p = findChar(text, pos, char, 1, false, count); return p < 0 ? null : { start: pos, end: p + 1 }; }
      case 'F': { const p = findChar(text, pos, char, -1, false, count); return p < 0 ? null : { start: p, end: pos + 1 }; }
      case 't': { const p = findChar(text, pos, char, 1, true, count); return p <= pos ? null : { start: pos, end: p }; }
      case 'T': { const p = findChar(text, pos, char, -1, true, count); return p < 0 || p >= pos ? null : { start: p + 1, end: pos + 1 }; }
      default: return null;
    }
  }
  function applyOp(op, range) {
    const text = $('editor').value;
    if (!range || range.end <= range.start) { viResetPending(); return; }
    vi.register = { text: text.slice(range.start, range.end), linewise: !!range.linewise };
    if (op !== 'y') viEdit(range.start, range.end, '');
    const after = $('editor').value;
    const target = Math.min(range.start, after.length);
    viResetPending();
    if (op === 'c') startInsert(target);
    else setCaret(target);
  }
  function operatorTarget(key) {
    const text = $('editor').value, pos = viCaretPos();
    const count = parseInt(vi.count, 10) || 1;
    const eff = vi.opCount * count;
    if (key === vi.op) { applyOp(vi.op, linewiseRange(text, pos, eff, false)); return; }
    if (key === 'g') { vi.waiting = 'g'; return; }
    if (key === 'f' || key === 'F' || key === 't' || key === 'T') { vi.waiting = key; return; }
    const range = rangeForMotion(key, eff);
    if (range) applyOp(vi.op, range); else viResetPending();
  }
  function motionOrOp(key, count, char) {
    if (vi.op) {
      const range = rangeForMotion(key, vi.opCount * count, char);
      if (range) applyOp(vi.op, range); else viResetPending();
      return;
    }
    const pos = motionPosition(key, count, char);
    if (pos !== null) { if (vi.mode === 'visual') setVisual(pos); else setCaret(pos); }
    viResetPending();
  }
  function deleteChars(count, before) {
    const text = $('editor').value, pos = viCaretPos();
    let start, end;
    if (before) { start = Math.max(lineStartAt(text, pos), pos - count); end = pos; }
    else { end = Math.min(lineEndAt(text, pos), pos + count); start = Math.min(pos, end); }
    if (end <= start) return;
    vi.register = { text: text.slice(start, end), linewise: false };
    viEdit(start, end, '');
    setCaret(start);
  }
  function replaceChars(char, count) {
    const text = $('editor').value, pos = viCaretPos();
    const end = Math.min(lineEndAt(text, pos), pos + count);
    if (end <= pos) return;
    viEdit(pos, end, char.repeat(end - pos));
    setCaret(end - 1);
  }
  function pasteRegister(before) {
    const text = $('editor').value, pos = viCaretPos(), reg = vi.register;
    if (!reg.text) return;
    if (reg.linewise) {
      let at = before ? lineStartAt(text, pos) : Math.min(text.length, lineEndAt(text, pos) + 1);
      let payload = reg.text;
      if (at === text.length && text.length && !text.endsWith('\n')) payload = '\n' + payload.replace(/\n$/, '');
      viEdit(at, at, payload);
      setCaret(before ? at : at + (payload.startsWith('\n') ? 1 : 0));
      return;
    }
    const at = !before && pos < text.length && text[pos] !== '\n' ? pos + 1 : pos;
    viEdit(at, at, reg.text);
    setCaret(at + reg.text.length - 1);
  }
  function specialOp(key, count) {
    const text = $('editor').value, pos = viCaretPos();
    if (key === 'D') {
      const end = lineEndAt(text, pos);
      if (end > pos) { vi.register = { text: text.slice(pos, end), linewise: false }; viEdit(pos, end, ''); }
      setCaret(pos);
      return;
    }
    if (key === 'C') {
      const end = lineEndAt(text, pos);
      if (end > pos) { vi.register = { text: text.slice(pos, end), linewise: false }; viEdit(pos, end, ''); }
      startInsert(pos);
      return;
    }
    if (key === 'Y') {
      const range = linewiseRange(text, pos, count, false);
      vi.register = { text: text.slice(range.start, range.end), linewise: true };
      setCaret(pos);
      return;
    }
    if (key === 'S') {
      const range = linewiseRange(text, pos, count, false);
      vi.register = { text: text.slice(range.start, range.end), linewise: true };
      viEdit(range.start, range.end, '');
      startInsert(range.start);
    }
  }
  function setVisual(cursor) {
    const editor = $('editor');
    const start = Math.min(vi.anchor, cursor), end = Math.max(vi.anchor, cursor);
    editor.setSelectionRange(start, end, cursor < vi.anchor ? 'backward' : 'forward');
    scrollCaretIntoView();
    updateBlockCaret();
  }
  function enterVisual(linewise) {
    const text = $('editor').value, pos = viCaretPos();
    vi.anchor = linewise ? lineStartAt(text, pos) : pos;
    vi.visualLine = linewise;
    viSetMode('visual');
    setVisual(linewise ? lineEndAt(text, pos) : pos);
  }
  function applyVisualOp(key) {
    const editor = $('editor'), text = editor.value;
    let start = editor.selectionStart, end = editor.selectionEnd;
    if (vi.visualLine) {
      start = lineStartAt(text, start);
      const last = Math.max(start, end > start ? end - 1 : end);
      const le = lineEndAt(text, last);
      end = le < text.length ? le + 1 : le;
    } else if (end < text.length) {
      end += 1;
    }
    vi.register = { text: text.slice(start, end), linewise: vi.visualLine };
    viSetMode('normal');
    if (key === 'y') { setCaret(start); return; }
    if (end > start) viEdit(start, end, '');
    if (key === 'c') startInsert(Math.min(start, $('editor').value.length));
    else setCaret(start);
  }
  function handleVisualKey(key) {
    const editor = $('editor'), text = editor.value;
    const count = parseInt(vi.count, 10) || 1;
    const cursor = viCaretPos();
    switch (key) {
      case 'h': case 'ArrowLeft': case 'Backspace': setVisual(Math.max(0, cursor - count)); vi.count = ''; updateBlockCaret(); return;
      case 'l': case 'ArrowRight': case ' ': setVisual(Math.min(text.length, cursor + count)); vi.count = ''; updateBlockCaret(); return;
      case 'j': case 'ArrowDown': case 'Enter': setVisual(moveVertical(text, cursor, 1, count)); vi.count = ''; updateBlockCaret(); return;
      case 'k': case 'ArrowUp': setVisual(moveVertical(text, cursor, -1, count)); vi.count = ''; updateBlockCaret(); return;
      case '0': case 'Home': setVisual(lineStartAt(text, cursor)); vi.count = ''; updateBlockCaret(); return;
      case '^': setVisual(firstNonBlank(text, lineStartAt(text, cursor), lineEndAt(text, cursor))); vi.count = ''; updateBlockCaret(); return;
      case '$': case 'End': setVisual(lineEndAt(text, cursor)); vi.count = ''; updateBlockCaret(); return;
      case 'w': case 'W': setVisual(moveWordForward(text, cursor, count, key === 'W')); vi.count = ''; updateBlockCaret(); return;
      case 'b': case 'B': setVisual(moveWordBackward(text, cursor, count, key === 'B')); vi.count = ''; updateBlockCaret(); return;
      case 'e': case 'E': setVisual(moveWordEnd(text, cursor, count, key === 'E')); vi.count = ''; updateBlockCaret(); return;
      case 'G': setVisual(goLine(text, count)); vi.count = ''; updateBlockCaret(); return;
      case 'g': vi.waiting = 'g'; return;
      case 'f': case 'F': case 't': case 'T': vi.waiting = key; return;
      case 'v': { const pos = viCaretPos(); viSetMode('normal'); setCaret(pos); return; }
      case 'V': vi.visualLine = !vi.visualLine; refreshModeBadge(); return;
      case 'd': case 'x': case 'y': case 'c': vi.count = ''; applyVisualOp(key); return;
      default: vi.count = ''; updateBlockCaret(); return;
    }
  }
  // --- Undo history --------------------------------------------------------
  // Chromium's native textarea redo drops content when a single edit replaced
  // everything up to the end of the buffer, so the editor keeps its own stack.
  const HISTORY_LIMIT = 200;
  const HISTORY_CHARS = 8000000;
  const HISTORY_TYPING = new Set([
    'insertText', 'insertCompositionText', 'insertLineBreak', 'insertParagraph',
    'deleteContentBackward', 'deleteContentForward', 'deleteWordBackward', 'deleteWordForward',
    'deleteSoftLineBackward', 'deleteSoftLineForward', 'deleteHardLineBackward', 'deleteHardLineForward'
  ]);
  const undoHistory = { states: [{ value: '', start: 0, end: 0 }], index: 0, chars: 0, lastType: '', lastTime: 0 };
  function historyReset() {
    const editor = $('editor');
    const state = { value: editor.value, start: editor.selectionStart, end: editor.selectionEnd };
    undoHistory.states = [state]; undoHistory.index = 0; undoHistory.chars = state.value.length;
    undoHistory.lastType = ''; undoHistory.lastTime = 0;
  }
  function historySnapshot() {
    const editor = $('editor');
    return { value: editor.value, start: editor.selectionStart, end: editor.selectionEnd };
  }
  function historyPrune() {
    while (undoHistory.states.length > 1 && (undoHistory.states.length > HISTORY_LIMIT || undoHistory.chars > HISTORY_CHARS)) {
      if (undoHistory.index > 0) {
        undoHistory.chars -= undoHistory.states[0].value.length; undoHistory.states.shift(); undoHistory.index--;
      } else {
        undoHistory.chars -= undoHistory.states[undoHistory.states.length - 1].value.length; undoHistory.states.pop();
      }
    }
  }
  function historyRecord(inputType = '') {
    if (state.path === null) return;
    const editor = $('editor');
    const current = undoHistory.states[undoHistory.index];
    if (!current || current.value === editor.value) return;
    const now = performance.now();
    const typing = !vi.executing && HISTORY_TYPING.has(inputType);
    if (typing && undoHistory.lastType === 'typing' && now - undoHistory.lastTime < 900 && undoHistory.index === undoHistory.states.length - 1) {
      undoHistory.chars += editor.value.length - current.value.length;
      undoHistory.states[undoHistory.index] = historySnapshot();
    } else {
      if (undoHistory.index < undoHistory.states.length - 1) {
        for (let i = undoHistory.index + 1; i < undoHistory.states.length; i++) undoHistory.chars -= undoHistory.states[i].value.length;
        undoHistory.states.length = undoHistory.index + 1;
      }
      undoHistory.states.push(historySnapshot());
      undoHistory.index = undoHistory.states.length - 1;
      undoHistory.chars += editor.value.length;
    }
    undoHistory.lastType = typing ? 'typing' : 'edit';
    undoHistory.lastTime = now;
    historyPrune();
  }
  function historyApply(state) {
    const editor = $('editor');
    hideComplete();
    editor.value = state.value;
    const start = Math.max(0, Math.min(state.start, editor.value.length));
    const end = Math.max(start, Math.min(state.end, editor.value.length));
    editor.setSelectionRange(start, end);
    refreshEditorStatus(); renderHighlight(); updateGutter(); syncHighlightScroll();
    scrollCaretIntoView(); updateBlockCaret();
  }
  function historyUndo() {
    if (undoHistory.index <= 0) return;
    undoHistory.index--; undoHistory.lastType = '';
    historyApply(undoHistory.states[undoHistory.index]);
  }
  function historyRedo() {
    if (undoHistory.index >= undoHistory.states.length - 1) return;
    undoHistory.index++; undoHistory.lastType = '';
    historyApply(undoHistory.states[undoHistory.index]);
  }
  function historyTouchSelection() {
    const state = undoHistory.states[undoHistory.index];
    if (!state) return;
    state.start = $('editor').selectionStart; state.end = $('editor').selectionEnd;
  }
  function viUndo() {
    viResetPending();
    $('editor').focus();
    historyUndo();
  }
  function viRedo() {
    viResetPending();
    $('editor').focus();
    historyRedo();
  }
  function viEscape() {
    if (vi.mode === 'visual') { const pos = viCaretPos(); viSetMode('normal'); setCaret(pos); return; }
    if (vi.mode === 'command') { closeCommand(); return; }
    const pos = viCaretPos();
    viResetPending();
    setCaret(pos);
  }
  function openCommand() {
    if (state.path === null) return;
    hideComplete();
    viSetMode('command');
    $('vi-command-bar').hidden = false;
    $('vi-command').value = '';
    $('vi-command').focus();
  }
  function closeCommand(focus = true) {
    $('vi-command-bar').hidden = true;
    viSetMode('normal');
    if (focus && state.path !== null) $('editor').focus();
  }
  async function runCommand(input) {
    closeCommand(false);
    const command = (input || '').trim();
    if (!command) { if (state.path !== null) $('editor').focus(); return; }
    if (command === 'w' || command === 'write') {
      await saveFile();
    } else if (command === 'q' || command === 'quit') {
      if (dirty()) notify(t('forceQuitHint'));
      else clearEditor();
    } else if (command === 'q!' || command === 'quit!') {
      clearEditor();
    } else if (command === 'wq' || command === 'wq!' || command === 'x') {
      if (await saveFile()) clearEditor();
    } else {
      notify(t('unknownCommand', { command }));
    }
    if (state.path !== null) $('editor').focus();
  }
  function resolveWaiting(key) {
    const waiting = vi.waiting;
    vi.waiting = null;
    if (key === 'Escape') { viResetPending(); return; }
    if (waiting === 'g') {
      if (key === 'g') motionOrOp('gg', parseInt(vi.count, 10) || 1);
      else viResetPending();
      return;
    }
    if (waiting === 'r') {
      if (key.length === 1) replaceChars(key, parseInt(vi.count, 10) || 1);
      viResetPending();
      return;
    }
    if (key.length === 1) motionOrOp(waiting, parseInt(vi.count, 10) || 1, key);
    else viResetPending();
  }
  function handleViKey(key) {
    if (key === 'Escape') { viEscape(); return; }
    if (vi.waiting) { resolveWaiting(key); return; }
    if (/^[1-9]$/.test(key) || (key === '0' && vi.count !== '')) { vi.count += key; updateBlockCaret(); return; }
    if (vi.mode === 'visual') { handleVisualKey(key); return; }
    if (vi.op) { operatorTarget(key); return; }
    const text = $('editor').value, pos = viCaretPos();
    const count = parseInt(vi.count, 10) || 1;
    const done = () => { vi.count = ''; updateBlockCaret(); };
    switch (key) {
      case 'h': case 'ArrowLeft': case 'Backspace': setCaret(Math.max(0, pos - count)); done(); return;
      case 'l': case 'ArrowRight': case ' ': setCaret(Math.min(text.length, pos + count)); done(); return;
      case 'j': case 'ArrowDown': case 'Enter': setCaret(moveVertical(text, pos, 1, count)); done(); return;
      case 'k': case 'ArrowUp': setCaret(moveVertical(text, pos, -1, count)); done(); return;
      case '0': case 'Home': setCaret(lineStartAt(text, pos)); done(); return;
      case '^': setCaret(firstNonBlank(text, lineStartAt(text, pos), lineEndAt(text, pos))); done(); return;
      case '$': case 'End': {
        const start = lineStartAt(text, pos), end = lineEndAt(text, pos);
        setCaret(end > start ? end - 1 : end); done(); return;
      }
      case 'w': case 'W': setCaret(moveWordForward(text, pos, count, key === 'W')); done(); return;
      case 'b': case 'B': setCaret(moveWordBackward(text, pos, count, key === 'B')); done(); return;
      case 'e': case 'E': setCaret(moveWordEnd(text, pos, count, key === 'E')); done(); return;
      case 'G': setCaret(goLine(text, count)); done(); return;
      case 'g': vi.waiting = 'g'; return;
      case 'f': case 'F': case 't': case 'T': vi.waiting = key; return;
      case 'i': vi.count = ''; startInsert(pos); return;
      case 'a': vi.count = ''; startInsert(text[pos] === '\n' || pos >= text.length ? pos : pos + 1); return;
      case 'I': vi.count = ''; startInsert(firstNonBlank(text, lineStartAt(text, pos), lineEndAt(text, pos))); return;
      case 'A': vi.count = ''; startInsert(lineEndAt(text, pos)); return;
      case 'o': { const at = lineEndAt(text, pos); vi.count = ''; viEdit(at, at, '\n'); startInsert(at + 1); return; }
      case 'O': { const at = lineStartAt(text, pos); vi.count = ''; viEdit(at, at, '\n'); startInsert(at); return; }
      case 'x': deleteChars(count, false); done(); return;
      case 'X': deleteChars(count, true); done(); return;
      case 's': vi.count = ''; deleteChars(count, false); startInsert(viCaretPos()); return;
      case 'S': case 'D': case 'C': case 'Y': specialOp(key, count); done(); return;
      case 'p': case 'P': pasteRegister(key === 'P'); done(); return;
      case 'r': vi.waiting = 'r'; return;
      case 'v': vi.count = ''; enterVisual(false); return;
      case 'V': vi.count = ''; enterVisual(true); return;
      case 'u': done(); viUndo(); return;
      case ':': done(); openCommand(); return;
      case 'd': case 'y': case 'c': vi.op = key; vi.opCount = count; vi.count = ''; updateBlockCaret(); return;
      default: done(); return;
    }
  }
  function viKeydown(event) {
    if (state.path === null) return;
    if (event.isComposing) return;
    const key = event.key;
    if (vi.mode === 'insert') {
      if (key === 'Escape' || (event.ctrlKey && key === '[')) { event.preventDefault(); finishInsert(); }
      else if (event.ctrlKey && !event.altKey && !event.metaKey) {
        const lower = key.toLowerCase();
        if (lower === 'z') { event.preventDefault(); if (event.shiftKey) viRedo(); else viUndo(); }
        else if (lower === 'y') { event.preventDefault(); viRedo(); }
      }
      return;
    }
    if (vi.mode === 'command') return;
    if (event.altKey || event.metaKey) return;
    if (event.ctrlKey) {
      const lower = key.toLowerCase();
      if (lower === 'r' || lower === 'y') { event.preventDefault(); viRedo(); return; }
      if (lower === 'z') { event.preventDefault(); if (event.shiftKey) viRedo(); else viUndo(); return; }
      if (key === '[') { event.preventDefault(); viEscape(); return; }
      return;
    }
    if (key === 'Shift' || key === 'Control' || key === 'Alt' || key === 'Meta' || key === 'CapsLock' || key === 'Dead') return;
    event.preventDefault();
    handleViKey(key);
  }
  $('editor').addEventListener('keydown', viKeydown);
  $('editor').addEventListener('click', updateBlockCaret);
  $('editor').addEventListener('keyup', () => { if (vi.mode !== 'insert') updateBlockCaret(); });
  document.addEventListener('selectionchange', () => {
    if (document.activeElement !== $('editor')) return;
    updateGutter();
    if (vi.mode === 'normal' || vi.mode === 'visual') updateBlockCaret();
  });
  window.addEventListener('resize', updateGutter);
  $('vi-command').addEventListener('keydown', event => {
    if (event.key === 'Escape') { event.preventDefault(); closeCommand(); }
    else if (event.key === 'Enter') { event.preventDefault(); runCommand($('vi-command').value); }
  });
  async function initialize() {
    try {
      if (!tauri?.event?.listen) throw new Error(t('cannotListen'));
      await tauri.event.listen('turn-event', handleTurn);
      await tauri.event.listen('terminal-output', event => handleTerminalOutput(event.payload));
      await tauri.event.listen('terminal-exit', event => handleTerminalExit(event.payload));
      await tauri.event.listen('mcp-status', event => {
        if (Array.isArray(event.payload)) applyMcpServers(event.payload);
      });
      const data = await invoke('bootstrap'); state.workspaces = data.workspaces || []; state.active = normalizeActive(data.active);
      state.providerText = data.provider || null; state.modelText = data.model || null; state.connectError = false;
      state.models = Array.isArray(data.models) ? data.models : [];
      state.ccModels = state.models.filter(model => !isRouteModel(model.id));
      state.agentRoutes = Array.isArray(data.routes) ? data.routes : [];
      state.tokenTotals = normalizeTokenTotals(data.tokenUsage);
      state.defaultModel = data.model || '';
      state.modelChoice = savedModelChoice();
      rebuildModelOptions();
      renderModelSelect();
      renderAgentRoutes();
      $('provider').textContent = currentProviderText(); $('model').textContent = currentModelText() || t('noModel'); renderWorkspaces();
      renderConversation(data.conversation);
      if (state.active === null) renderFileTree(); else loadFileTree();
      renderStatusBar();
      renderTokenTotals();
      loadSkills();
      loadScm();
    } catch (error) {
      state.connectError = true; state.providerText = null; state.modelText = null;
      $('provider').textContent = t('connectFailed'); $('model').textContent = t('checkConfig'); notify(error);
    }
  }
  // --- Startup animation ----------------------------------------------------
  const BOOT_KEY = 'muxi.bootAnimation';
  function savedBootAnimation() {
    try { return localStorage.getItem(BOOT_KEY) !== 'off'; } catch { return true; }
  }
  function setBootAnimation(enabled) {
    try { localStorage.setItem(BOOT_KEY, enabled ? 'on' : 'off'); } catch {}
  }
  // Shows the boot sequence, runs `task`, and never holds the app hostage:
  // the overlay lifts after the task, an immediate click/key press, or 6s.
  function bootSequence(task) {
    const node = $('boot-splash');
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (!node || SCM_WINDOW || reduced || !savedBootAnimation()) {
      node?.remove();
      return task();
    }
    node.classList.add('armed');
    const status = $('boot-status');
    const bar = $('boot-progress');
    const percent = $('boot-percent');
    const field = node.querySelector('.boot-particles');
    if (field) {
      for (let index = 0; index < 28; index++) {
        const dot = document.createElement('i');
        dot.style.setProperty('--x', `${(Math.random() * 100).toFixed(2)}%`);
        dot.style.setProperty('--delay', `${(-Math.random() * 7).toFixed(2)}s`);
        dot.style.setProperty('--duration', `${(3.4 + Math.random() * 5).toFixed(2)}s`);
        dot.style.setProperty('--size', `${(1 + Math.random() * 2.2).toFixed(2)}px`);
        field.append(dot);
      }
    }
    const started = performance.now();
    let progress = 0;
    let finished = false;
    let guard = 0;
    const skips = new AbortController();
    const paintStatus = () => {
      const elapsed = performance.now() - started;
      status.textContent = t(elapsed > 1600 ? 'bootCore' : elapsed > 800 ? 'bootWorkspace' : 'bootLoading');
    };
    const tick = setInterval(() => {
      const elapsed = performance.now() - started;
      progress = Math.max(progress, Math.min(90, 6 + elapsed / 21));
      bar.style.width = `${progress}%`;
      percent.textContent = `${Math.round(progress)}%`;
      paintStatus();
    }, 90);
    paintStatus();
    let liftTimer = 0;
    let rampTimer = 0;
    let lifted = false;
    const lift = () => {
      if (lifted) return;
      lifted = true;
      clearTimeout(liftTimer);
      clearInterval(rampTimer);
      skips.abort();
      bar.style.width = '100%';
      percent.textContent = '100%';
      status.textContent = t('bootReady');
      node.classList.add('done');
      setTimeout(() => node.remove(), 700);
    };
    const finish = immediate => {
      if (finished) {
        if (immediate === true) lift();
        return;
      }
      finished = true;
      clearInterval(tick);
      clearTimeout(guard);
      if (immediate === true) {
        lift();
        return;
      }
      // Smoothly finish the bar over the remaining minimum display time
      // instead of snapping to 100% the moment bootstrap returns.
      const hold = Math.max(0, 1900 - (performance.now() - started));
      const from = progress;
      const rampStart = performance.now();
      rampTimer = setInterval(() => {
        const share = hold === 0 ? 1 : Math.min(1, (performance.now() - rampStart) / hold);
        progress = from + (100 - from) * share;
        bar.style.width = `${progress}%`;
        percent.textContent = `${Math.round(progress)}%`;
      }, 60);
      liftTimer = setTimeout(lift, hold);
    };
    node.addEventListener('click', () => finish(true), { signal: skips.signal });
    document.addEventListener('keydown', () => finish(true), { signal: skips.signal });
    guard = setTimeout(finish, 6000);
    return Promise.resolve().then(task).finally(() => finish(false));
  }
  language = savedLanguage();
  state.avatar = savedAvatar();
  state.agentName = savedAgentName();
  state.agentInstructions = savedAgentInstructions();
  migrateMode();
  state.mode = savedMode();
  try { localStorage.setItem(MODE_KEY, state.mode); } catch {}
  state.appMode = savedAppMode();
  state.collapsed = savedCollapsed();
  initTerminalSetting();
  initTerminalPanel();
  applyLanguage();
  applyAppMode();
  applyComposerExpanded(savedComposerExpanded());
  applySidebarWidth(savedSidebarWidth());
  applySidebarHidden(savedSidebarHidden());
  applyChatWidth(savedChatWidth());
  if (SCM_WINDOW) {
    // Standalone commit window: only the panel is visible, so it starts shown
    // and expanded before the first git refresh renders into it.
    scmUi.visible = true;
    scmUi.expanded = true;
    $('scm-panel').hidden = false;
    applyScmExpanded();
  }
  bootSequence(initialize);
})();
