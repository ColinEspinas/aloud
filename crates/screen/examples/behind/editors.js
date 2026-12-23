// The editors other sites are made with, on one page. Each writes down what
// it holds itself, not what is seen: what it doesn't know isn't sent.
//
//   npm install react@18 react-dom@18 quill@2 lexical @lexical/rich-text \
//     prosemirror-state prosemirror-view prosemirror-model \
//     prosemirror-schema-basic prosemirror-keymap prosemirror-commands esbuild
//   npx esbuild editors.js --bundle --outfile=editors.bundle.js
import Quill from 'quill';
import { EditorState } from 'prosemirror-state';
import { EditorView } from 'prosemirror-view';
import { schema } from 'prosemirror-schema-basic';
import { keymap } from 'prosemirror-keymap';
import { baseKeymap } from 'prosemirror-commands';
import { createEditor, $getRoot } from 'lexical';
import { registerRichText } from '@lexical/rich-text';
import React from 'react';
import { createRoot } from 'react-dom/client';

let last = Promise.resolve();
const note = said => { last = last.then(() => fetch('/note', { method: 'POST', body: said })).catch(() => {}); };

const quill = new Quill('#quill');
quill.root.setAttribute('aria-label', 'Quill');
quill.root.setAttribute('role', 'textbox');
quill.on('text-change', () => note('Quill=' + quill.getText().trim()));

const view = new EditorView(document.getElementById('prose'), {
  state: EditorState.create({ schema, plugins: [keymap(baseKeymap)] }),
  attributes: { 'aria-label': 'ProseMirror', role: 'textbox' },
  dispatchTransaction(change) {
    this.updateState(this.state.apply(change));
    if (change.docChanged) note('ProseMirror=' + this.state.doc.textBetween(0, this.state.doc.content.size, '⏎'));
  },
});

const editor = createEditor({ namespace: 'trial', onError: error => note('broke: ' + error) });
editor.setRootElement(document.getElementById('lexical'));
registerRichText(editor);
editor.registerTextContentListener(text => note('Lexical=' + text.trim()));

const Field = () => {
  const [text, change] = React.useState('');
  React.useEffect(() => note('React=' + text), [text]);
  return React.createElement('input', { 'aria-label': 'React', value: text, onChange: event => change(event.target.value) });
};
createRoot(document.getElementById('react')).render(React.createElement(Field));
note('ready');
