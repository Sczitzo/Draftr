# Draftr

Draftr is a free, open-source dictation app for 64-bit Windows 10 and 11. Hold a key, speak, and release it to type where you're working. You can also transcribe recordings, take meeting notes, and edit text by voice.

**Dictation, file transcription, and meeting recording run on your PC.** The Windows bundle includes an English speech model. AI rewrites, summaries, and screen answers depend on the model you choose.

[Download for Windows](https://github.com/Sczitzo/draftr/releases/latest) · [Try your first dictation](#get-started) · [See the features](#feature-tour) · [Read the limitations](#limitations-and-privacy)

![Draftr transcribing a sample dictation live, with the spoken words appearing under the recording controls.](docs/images/readme/dictation.png)

## Get started

1. Download the file ending in **`-windows-x64.zip`** from the [latest release](https://github.com/Sczitzo/draftr/releases/latest). It's a large download because it includes the speech model and supporting files.
2. Extract the whole ZIP and open **`Draftr.exe`** from the extracted folder.
3. Open Notepad, place the cursor in the document, then hold **Right Ctrl** and say “This is my first dictation.” Release the key to paste the text.
4. If nothing appears, try the **Voice test monitor** on Draftr's **Home** screen. If Draftr recognized the words but couldn't paste them, check **Recovery** in Draftr.

## Feature tour

[Voice typing](#voice-typing) · [File transcription](#file-transcription) · [Meeting notes](#meeting-notes) · [Prompt Lab](#prompt-lab) · [Transforms](#transforms) · [Command Mode](#command-mode) · [Ask Screen](#ask-screen) · [Personalization and workspace](#personalization-and-workspace)

The screenshots use sample content from Draftr for Windows.

### Voice typing

Hold **Right Ctrl** to speak and release to paste. You can change the shortcut, turn on **Quiet Mode** for softer speech, or enable media pausing while you talk. Draftr attempts to restore your previous clipboard item after pasting. If the receiving app blocks paste, Draftr keeps the text in **Recovery**.

![Draftr's Home screen with the Right Ctrl shortcut, Quiet Mode switch, and Voice test monitor.](docs/images/readme/voice-typing.png)

### File transcription

Drop a recording on **Transcribe audio file** on **Home**, or choose **Open audio file**. You can copy the transcript, send it to Prompt Lab, or save it to Meetings. The file is transcribed locally. Common formats include WAV, MP3, M4A, FLAC, and the audio track in an MP4 when Windows can decode it.

![The Transcribe audio file card on Home, with a file picker and drop area.](docs/images/readme/file-transcription.png)

### Meeting notes

Open **Meetings** and choose **Start meeting** to capture your microphone and, if selected, computer audio. Draftr records from your PC without sending a bot into the call. Review the transcript and action items in the archive. Summaries and questions about a meeting use your selected AI model.

![Meetings archive with microphone and system audio capture controls, plus a sample meeting with Summary, My Notes, Tasks, and Transcript tabs.](docs/images/readme/meetings.png)

### Prompt Lab

Open **Writing → Prompt Lab**, then type or dictate a rough prompt. Use **Check** for feedback and add your own instructions in **Annotations** before you ask Draftr to revise the draft. Prompt checking and rewriting need a configured AI model.

![Prompt Lab with a draft editor, a model selector, and an Annotations area for notes before an AI-assisted revision.](docs/images/readme/prompt-lab.png)

### Rewrite text

Open **Writing → Rewrite text**. Paste some text and highlight a passage, or choose **Try sample** to start with a selection. Choose **Edit selection** to open the recipe menu. **Manage recipes** lets you change or save the instructions behind those edits. AI rewrites use a local model. Your Rewrite draft stays available while Draftr is open.

![The Rewrite text tab with Edit selection active above a sample email.](docs/images/readme/transforms.png)

### Command Mode

Set a **Command Mode hotkey** in **Settings → General**. Highlight text in another app, hold that shortcut, and say an instruction such as “make this shorter.” This uses your chosen text AI model. It also depends on the other app allowing Draftr to read the selection and paste the result.

![Settings showing the separate Command Mode hotkey under the dictation shortcut.](docs/images/readme/command-mode.png)

### Ask Screen

Choose **Ask screen** on **Home** or use its own shortcut, then ask about what is visible. Draftr captures an image when you ask and can read the answer aloud. Use a local Ollama vision model to keep the image on your PC. If you enable a cloud model for this feature, the request sends screen content to that provider.

![The Ask screen button beside the dictation shortcut on Draftr's Home screen.](docs/images/readme/ask-screen.png)

### Personalization and workspace

#### Dictionary and snippets

Choose **Open Dictionary** on **Home** or open **Dictionary & voice snippets** in **Settings → Voice & AI**. **Dictation Only** has a direct **Dictionary** tab. Add names, technical terms, or spelling replacements, or save a spoken trigger such as “my sign-off” to insert a longer phrase while dictating.

![Dictionary and snippets with tabs for switching between saved words and voice snippets, and fields for a heard word and its preferred spelling.](docs/images/readme/dictionary.png)

#### Dictation tone

Open **Settings → Voice & AI → Dictation tone** to compare five presets and pick a default for each writing context. Expand **Compare your own text** to try all five with your selected local cleanup model. Review the generated wording for changes in meaning.

![Dictation tone in Voice & AI settings with five tone examples and a control to compare your own text.](docs/images/readme/style.png)

#### Writing preferences

Open **Settings → Voice & AI → Writing preferences** to save examples of your writing, adjust formatting, and choose an automatic cleanup level. This section uses the same writing context as **Dictation tone**.

![Writing preferences expanded in Voice & AI, showing the shared context, writing samples, formatting, and cleanup controls.](docs/images/readme/writing-preferences.png)

#### Insights and history

Open **Insights** to see speaking pace and dictation activity. Use its **History** tab to find recent text and copy it again.

![The Insights page with speaking pace, recent activity, and a History tab.](docs/images/readme/insights.png)

#### Scratchpad

Keep short notes and checklists in **Scratchpad**. Pin a note you return to or group notes into folders.

![Scratchpad's first-run screen with search, pinned notes, folders, and a Create First Note button.](docs/images/readme/scratchpad.png)

#### Tasks

Use **Tasks** to review checklists from Scratchpad and tasks from meeting notes together. You can also add a task directly and jump back to its source.

![Tasks showing open items from a sample meeting, along with filters and an Open source button.](docs/images/readme/tasks.png)

#### Themes, layouts, and Dictation Only

Choose **Writer's desk**, **Sidebar**, or **Compact** in **Settings → Appearance**. If voice typing is all you need, **Settings → General → App mode → Dictation Only** gives you a smaller workspace.

![Appearance settings showing light, dark, and high-contrast themes and the Writer's desk, Sidebar, and Compact layout choices.](docs/images/readme/appearance.png)

## Limitations and privacy

- **Windows and languages.** The downloadable app is for 64-bit Windows 10 and 11 on Intel or AMD PCs. The bundled speech model is English-only. For other supported languages, install a multilingual Whisper model in **Settings → Voice & AI**.
- **Speech accuracy.** Check names, numbers, technical terms, and punctuation. Mid-sentence pauses can still create stray punctuation, and you may need to fix fillers or spoken corrections yourself.
- **Pasting has limits.** Some apps and windows running as administrator can block automatic paste or voice editing. Use **Recovery** to retrieve a dictation if this happens.
- **Local AI is a separate setup.** Set up a supported model for AI Cleanup, Transforms, Command Mode, Prompt Lab, and meeting summaries. Local models may need extra disk space and take longer to start. Review rewrites before sending. The Professional Email recipe can misread a recipient or an approval condition.
- **Meeting audio has limits.** Multiple people can share one system-audio track, so check speaker labels and decisions before sharing notes. Let people know you're recording.
- **Your settings determine what leaves your PC.** Speech recognition, file transcription, and recording are local. History, drafts, and notes are saved in your Windows user folder. If you choose a cloud AI or cloud voice provider, the feature sends what it needs, which can include selected text, transcripts, a screenshot, or spoken audio. Provider charges may apply. Checking for updates connects to GitHub.

## Help and source code

If something fails, say what you expected, what Windows version you use, and which feature or app you were using. You can [report a bug or suggest an improvement](https://github.com/Sczitzo/draftr/issues/new/choose).

<details>
<summary>Build Draftr from source</summary>

Install the Rust MSVC toolchain and the Windows SDK, then run the following in PowerShell.

```powershell
git clone https://github.com/Sczitzo/draftr.git
cd draftr
cargo test --locked
cargo build --release --locked
```

See [MECHANICS.md](MECHANICS.md) for runtime and verification details and the [benchmark guide](tools/benchmark/README.md) for the speech tests.

</details>

[MIT License](LICENSE) · [Third-party notices](NOTICE.md)
