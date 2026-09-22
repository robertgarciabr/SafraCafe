import os
from reportlab.lib.pagesizes import letter
from reportlab.lib import colors
from reportlab.lib.styles import getSampleStyleSheet, ParagraphStyle
from reportlab.platypus import (
    SimpleDocTemplate, Paragraph, Spacer, Table, TableStyle, PageBreak, KeepTogether, HRFlowable
)
from reportlab.pdfgen import canvas

class NumberedCanvas(canvas.Canvas):
    def __init__(self, *args, **kwargs):
        super(NumberedCanvas, self).__init__(*args, **kwargs)
        self._saved_page_states = []

    def showPage(self):
        self._saved_page_states.append(dict(self.__dict__))
        self._startPage()

    def save(self):
        num_pages = len(self._saved_page_states)
        for state in self._saved_page_states:
            self.__dict__.update(state)
            self.draw_page_decorations(num_pages)
            super(NumberedCanvas, self).showPage()
        super(NumberedCanvas, self).save()

    def draw_page_decorations(self, page_count):
        self.saveState()
        # Top banner line
        self.setStrokeColor(colors.HexColor('#0F172A'))
        self.setLineWidth(1)
        self.line(54, 750, 558, 750)
        
        # Header text
        self.setFont("Helvetica-Bold", 8)
        self.setFillColor(colors.HexColor('#475569'))
        self.drawString(54, 755, "RONALDO HOME SERVER — INFRAESTRUTURA SOBERANA DE CORREIO")
        self.setFont("Helvetica", 8)
        self.drawRightString(558, 755, "GUIA DE ADMINISTRAÇÃO & WEBMAIL")
        
        # Bottom footer line
        self.setStrokeColor(colors.HexColor('#CBD5E1'))
        self.setLineWidth(0.5)
        self.line(54, 45, 558, 45)
        
        # Footer text
        self.setFont("Helvetica", 8)
        self.setFillColor(colors.HexColor('#64748B'))
        self.drawString(54, 32, "Confidencial • Uso Exclusivo do Operador Mestre • GCP homeserver (Debian 12)")
        page_text = f"Página {self._pageNumber} de {page_count}"
        self.drawRightString(558, 32, page_text)
        self.restoreState()

def generate_pdf():
    pdf_path = r"d:\CODEX\SafraCafe\Guia_Administracao_Webmail_Stalwart_Roundcube.pdf"
    doc = SimpleDocTemplate(
        pdf_path,
        pagesize=letter,
        leftMargin=54,
        rightMargin=54,
        topMargin=54,
        bottomMargin=54
    )

    styles = getSampleStyleSheet()
    
    title_style = ParagraphStyle(
        'DocTitle',
        parent=styles['Normal'],
        fontName='Helvetica-Bold',
        fontSize=20,
        leading=24,
        textColor=colors.HexColor('#0F172A'),
        spaceAfter=6
    )
    
    subtitle_style = ParagraphStyle(
        'DocSubtitle',
        parent=styles['Normal'],
        fontName='Helvetica',
        fontSize=11,
        leading=15,
        textColor=colors.HexColor('#475569'),
        spaceAfter=15
    )

    h1_style = ParagraphStyle(
        'H1',
        parent=styles['Normal'],
        fontName='Helvetica-Bold',
        fontSize=13,
        leading=17,
        textColor=colors.HexColor('#0F172A'),
        spaceBefore=14,
        spaceAfter=6,
        keepWithNext=True
    )

    body_style = ParagraphStyle(
        'Body',
        parent=styles['Normal'],
        fontName='Helvetica',
        fontSize=9.5,
        leading=14,
        textColor=colors.HexColor('#334155'),
        spaceAfter=6
    )

    body_bold = ParagraphStyle(
        'BodyBold',
        parent=body_style,
        fontName='Helvetica-Bold'
    )

    code_style = ParagraphStyle(
        'CodeText',
        parent=styles['Normal'],
        fontName='Courier-Bold',
        fontSize=8.5,
        leading=12,
        textColor=colors.HexColor('#0F172A')
    )

    callout_text = ParagraphStyle(
        'CalloutText',
        parent=styles['Normal'],
        fontName='Helvetica',
        fontSize=9,
        leading=13,
        textColor=colors.HexColor('#1E293B')
    )

    story = []

    # Title & Metadata
    story.append(Paragraph("Manual de Operação: Servidor de E-mail Soberano", title_style))
    story.append(Paragraph("Gestão de Caixas Postais com Stalwart Mail Server & Acesso via Roundcube Webmail / Apps Desktop", subtitle_style))
    story.append(HRFlowable(width="100%", thickness=1.5, color=colors.HexColor('#0284C7'), spaceBefore=2, spaceAfter=14))

    # Visão Geral
    story.append(Paragraph("1. Visão Geral da Arquitetura de Correio", h1_style))
    overview_text = (
        "A infraestrutura de correio eletrônico do ecossistema <b>ronaldohomeserver.com</b> opera "
        "com soberania total sobre Debian 12 na Google Cloud Platform (VM homeserver). "
        "A stack é composta pelo servidor <b>Stalwart Mail Server</b> (desenvolvido em Rust com alta performance e "
        "baixíssimo consumo de RAM), pelo <b>Roundcube Webmail</b> (interface gráfica moderna com tema Elastic) "
        "e pelo <b>Caddy</b> como proxy reverso com emissão automática de certificados SSL/TLS (Let's Encrypt)."
    )
    story.append(Paragraph(overview_text, body_style))

    # Tabela de URLs e Portas
    story.append(Paragraph("2. Pontos de Acesso & Credenciais Mestres", h1_style))
    
    access_data = [
        [Paragraph("<b>Serviço</b>", body_bold), Paragraph("<b>Endereço / URL</b>", body_bold), Paragraph("<b>Finalidade & Credenciais</b>", body_bold)],
        [
            Paragraph("<b>Painel Stalwart</b><br/>(Admin Console)", body_style),
            Paragraph("https://mailadmin.ronaldohomeserver.com", code_style),
            Paragraph("Gestão de contas, domínios e cotas.<br/><b>Usuário:</b> admin<br/><b>Senha Ativa:</b> PkDAICmArd63nqBi", body_style)
        ],
        [
            Paragraph("<b>Webmail Roundcube</b><br/>(Interface Web)", body_style),
            Paragraph("https://webmail.ronaldohomeserver.com", code_style),
            Paragraph("Acesso diário do usuário para envio e leitura de e-mails via navegador web.", body_style)
        ],
        [
            Paragraph("<b>IMAPS (Entrada)</b>", body_style),
            Paragraph("mail.ronaldohomeserver.com:993", code_style),
            Paragraph("Leitura criptografada SSL/TLS para Thunderbird, Apple Mail, Outlook Desktop e iOS/Android.", body_style)
        ],
        [
            Paragraph("<b>SMTP (Saída)</b>", body_style),
            Paragraph("mail.ronaldohomeserver.com:587 / 465", code_style),
            Paragraph("Envio autenticado via STARTTLS (587) ou SSL direto (465) para aplicativos externos.", body_style)
        ]
    ]

    t_access = Table(access_data, colWidths=[110, 190, 204])
    t_access.setStyle(TableStyle([
        ('BACKGROUND', (0,0), (-1,0), colors.HexColor('#F1F5F9')),
        ('TEXTCOLOR', (0,0), (-1,0), colors.HexColor('#0F172A')),
        ('GRID', (0,0), (-1,-1), 0.5, colors.HexColor('#CBD5E1')),
        ('TOPPADDING', (0,0), (-1,-1), 6),
        ('BOTTOMPADDING', (0,0), (-1,-1), 6),
        ('VALIGN', (0,0), (-1,-1), 'TOP'),
    ]))
    story.append(t_access)
    story.append(Spacer(1, 10))

    # Passo a Passo de Criação de Caixas
    story.append(Paragraph("3. Passo a Passo: Criação de Novas Caixas Postais", h1_style))
    
    steps = [
        ("Passo 1: Acesso ao Console Administrativo", "Abra <b>https://mailadmin.ronaldohomeserver.com</b> no navegador. Efetue o login com o usuário <code>admin</code> e a senha ativa <code>PkDAICmArd63nqBi</code>."),
        ("Passo 2: Assistente de Primeiro Acesso", "No primeiro login, o Stalwart solicitará a confirmação do domínio primário (<b>ronaldohomeserver.com</b>) e a definição de uma senha mestre definitiva para o administrador."),
        ("Passo 3: Adicionar Nova Conta de E-mail", "No menu superior/lateral, navegue até <b>Directory</b> &gt; <b>Accounts</b> e clique no botão <b>Add Account</b>."),
        ("Passo 4: Configuração dos Dados da Conta", "Defina o endereço desejado (ex: <code>ronaldo@ronaldohomeserver.com</code> ou <code>contato@ronaldohomeserver.com</code>), o nome de exibição e uma senha forte."),
        ("Passo 5: Definição de Permissões & Salvar", "Mantenha as permissões padrão habilitadas (IMAP, POP3 e SMTP) e clique em <b>Save</b>. A caixa postal estará ativa instantaneamente no servidor.")
    ]

    for title, desc in steps:
        step_content = [
            Paragraph(f"<b>{title}</b>", body_bold),
            Paragraph(desc, body_style)
        ]
        t_step = Table([[step_content[0]], [step_content[1]]], colWidths=[504])
        t_step.setStyle(TableStyle([
            ('BACKGROUND', (0,0), (-1,-1), colors.HexColor('#F8FAFC')),
            ('BOX', (0,0), (-1,-1), 0.5, colors.HexColor('#E2E8F0')),
            ('LEFTPADDING', (0,0), (-1,-1), 10),
            ('RIGHTPADDING', (0,0), (-1,-1), 10),
            ('TOPPADDING', (0,0), (-1,-1), 4),
            ('BOTTOMPADDING', (0,0), (-1,-1), 4),
        ]))
        story.append(t_step)
        story.append(Spacer(1, 4))

    story.append(Spacer(1, 8))

    # Acesso via Webmail Roundcube
    story.append(Paragraph("4. Como Acessar via Webmail (Roundcube)", h1_style))
    roundcube_info = (
        "1. Acesse <b>https://webmail.ronaldohomeserver.com</b>.<br/>"
        "2. No campo <b>Username</b>, insira o e-mail completo recém-criado (ex: <code>ronaldo@ronaldohomeserver.com</code>).<br/>"
        "3. No campo <b>Password</b>, insira a senha definida no painel do Stalwart.<br/>"
        "4. Clique em <b>Login</b>. A interface carregará todas as pastas padrão (Caixa de Entrada, Enviados, Rascunhos, Lixeira, Spam)."
    )
    story.append(Paragraph(roundcube_info, body_style))

    story.append(Spacer(1, 8))

    # Configuração em Clientes Desktop
    story.append(Paragraph("5. Configuração no Thunderbird / Apple Mail / Outlook", h1_style))
    
    client_config_data = [
        [Paragraph("<b>Parâmetro</b>", body_bold), Paragraph("<b>Servidor de Entrada (Recebimento)</b>", body_bold), Paragraph("<b>Servidor de Saída (Envio)</b>", body_bold)],
        [Paragraph("<b>Protocolo</b>", body_style), Paragraph("IMAP", body_style), Paragraph("SMTP", body_style)],
        [Paragraph("<b>Nome do Servidor</b>", body_style), Paragraph("mail.ronaldohomeserver.com", code_style), Paragraph("mail.ronaldohomeserver.com", code_style)],
        [Paragraph("<b>Porta</b>", body_style), Paragraph("993", code_style), Paragraph("587", code_style)],
        [Paragraph("<b>Segurança da Conexão</b>", body_style), Paragraph("SSL/TLS", body_style), Paragraph("STARTTLS", body_style)],
        [Paragraph("<b>Método de Autenticação</b>", body_style), Paragraph("Senha Normal", body_style), Paragraph("Senha Normal", body_style)],
        [Paragraph("<b>Nome de Usuário</b>", body_style), Paragraph("Seu e-mail completo", body_style), Paragraph("Seu e-mail completo", body_style)]
    ]

    t_client = Table(client_config_data, colWidths=[130, 187, 187])
    t_client.setStyle(TableStyle([
        ('BACKGROUND', (0,0), (-1,0), colors.HexColor('#F1F5F9')),
        ('GRID', (0,0), (-1,-1), 0.5, colors.HexColor('#CBD5E1')),
        ('TOPPADDING', (0,0), (-1,-1), 5),
        ('BOTTOMPADDING', (0,0), (-1,-1), 5),
        ('VALIGN', (0,0), (-1,-1), 'MIDDLE'),
    ]))
    story.append(t_client)

    story.append(Spacer(1, 12))

    sec_notice = [
        Paragraph("<b>Aviso de Segurança, DNS & Operações:</b>", ParagraphStyle('W', parent=body_bold, textColor=colors.HexColor('#991B1B'))),
        Paragraph(
            "• <b>Arquitetura de DNS Híbrida:</b> As zonas de DNS estão ativas e sincronizadas no Google Cloud DNS e no Cloudflare com registros A, MX e SPF (<code>v=spf1 ip4:35.199.88.67 ~all</code>).<br/>"
            "• <b>Nuvem Cinza (DNS Only) em Correio:</b> Conforme o padrão RFC de e-mail, as portas IMAP/SMTP (<code>mail.ronaldohomeserver.com</code>) comunicam-se diretamente com o IP da VM GCP sem proxy reverso HTTP.<br/>"
            "• <b>Relay SMTP Externo (GCP Porta 25):</b> Para envios a domínios rígidos externos (Gmail/Outlook), utilize a opção de Smart Host / Relay configurada dentro da interface do Stalwart.<br/>"
            "• <b>Persistência & Backup:</b> Todas as mensagens e contas residem no volume Docker <code>safracafe_mail_data</code> e são preservadas nas rotinas de backup periódico da máquina virtual.",
            callout_text
        )
    ]
    t_sec = Table([[sec_notice[0]], [sec_notice[1]]], colWidths=[504])
    t_sec.setStyle(TableStyle([
        ('BACKGROUND', (0,0), (-1,-1), colors.HexColor('#FEF2F2')),
        ('BOX', (0,0), (-1,-1), 1, colors.HexColor('#F87171')),
        ('LEFTPADDING', (0,0), (-1,-1), 12),
        ('RIGHTPADDING', (0,0), (-1,-1), 12),
        ('TOPPADDING', (0,0), (-1,-1), 6),
        ('BOTTOMPADDING', (0,0), (-1,-1), 6),
    ]))
    story.append(t_sec)

    doc.build(story, canvasmaker=NumberedCanvas)
    print("PDF gerado com sucesso!")

if __name__ == '__main__':
    generate_pdf()
