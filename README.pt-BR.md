# InstaFlow

Biblioteca Rust para contas profissionais do Instagram. O exemplo recebe um comentário com a palavra QUERO, envia uma pergunta no Direct, responde publicamente e salva produto e nome. No fim, marca o contato para atendimento humano. A equipe precisa consultar essa marcação.

## Primeira execução

1. Instale Rust estável e clone o repositório. Para usar como dependência, consulte o [README em inglês](README.md).
2. No painel da Meta, configure Instagram API com Instagram Login, conecte uma conta profissional de teste e gere o token com as [permissões](COMPATIBILITY.md).
3. Defina as cinco variáveis de [.env.example](.env.example) no ambiente do processo. Escolha um segredo aleatório para IG_VERIFY_TOKEN. O programa não carrega o arquivo automaticamente.
4. Na raiz, rode `cargo run --example get_profile` e depois `cargo run --features sqlite --example manychat_example`.
5. Encaminhe HTTPS para 127.0.0.1 na porta 3000. Cadastre /webhooks/instagram com o mesmo token de verificação. Assine comments e messages no app e na conta. Preserve os bytes originais.
6. Com outra conta autorizada, comente QUERO. Responda às duas perguntas no Direct. Use STOP para interromper a automação. Ctrl+C encerra o servidor após drenar a fila.

Edite [catalog.json](examples/catalog.json) e reinicie para recarregar. Troque o ID ao mudar etapas. Use só um processo por banco e proteja o diretório. O exemplo com SQLite grava catalog.db e o padrão grava catalog.state. Os estados são independentes. Não alterne entre eles em uso. O modo em memória aceita None em Engine::open.

A fila tem 512 eventos. O servidor verifica a assinatura e grava o lote antes de confirmar no modo persistente. Uma operação de envio incerta exige revisão manual. Consulte [limitações e próximos passos](PROGRESS.md). Licença [MIT](LICENSE).
